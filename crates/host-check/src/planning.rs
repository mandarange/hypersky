//! Bounded synthetic planning. Worker threads see immutable proposals, not a
//! command port, an approval, a supervisor or a means of producing effects.
use super::*;
use std::collections::BTreeSet;
use std::time::Instant;

pub const PLAN_LIMIT: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Control,
    Reasoning,
    Vision,
    Speech,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Timeout,
    RateLimited,
    Server,
    InterruptedStream,
    Refused,
    Invalid,
    Cancelled,
    UnknownEffect,
}

#[derive(Clone, Copy, Debug)]
pub struct Proposal {
    pub role: Role,
    pub result: Result<Preview, Failure>,
}

/// Slice order is the intended order. All requests share one priority lane.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub request: HostRequest,
    pub primary: Proposal,
    pub backup: Option<Proposal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Planned {
    pub job: Job,
    pub role: Role,
    /// The primary failed and a matching, complete backup proposal was used.
    pub fallback: Option<Failure>,
}

#[derive(Clone, Copy, Debug)]
pub struct Resources {
    pub cores: u8,
    pub memory_percent: u8,
    pub hot: bool,
}

impl Resources {
    fn workers(self) -> usize {
        if self.hot || self.memory_percent >= 85 {
            1
        } else {
            (usize::from(self.cores) / 2).clamp(1, PLAN_LIMIT)
        }
    }
}

impl Node {
    fn validate(&self) -> Result<Option<Failure>, StopCode> {
        use Failure::*;
        if !self.request.valid() {
            return Err(StopCode::Rejected);
        }
        let (preview, fallback) = match self.primary.result {
            Ok(preview) => (preview, None),
            Err(reason @ (Timeout | RateLimited | Server | InterruptedStream)) => {
                let backup = self
                    .backup
                    .filter(|p| p.role == self.primary.role)
                    .ok_or(StopCode::Rejected)?;
                (backup.result.map_err(|_| StopCode::Rejected)?, Some(reason))
            }
            Err(_) => return Err(StopCode::Rejected),
        };
        // Neither a different action nor a different target/revision can be
        // smuggled in through a successful primary or fallback.
        if preview != self.request.preview {
            return Err(StopCode::Rejected);
        }
        Ok(fallback)
    }
}

fn validate_ordered(
    nodes: &[Node],
    resources: Resources,
    gate: &EmergencyStop,
    inspect: impl Fn(&Node) -> Result<Option<Failure>, StopCode> + Sync,
) -> Result<Vec<Option<Failure>>, StopCode> {
    if nodes.is_empty() || nodes.len() > PLAN_LIMIT {
        return Err(StopCode::Rejected);
    }
    let mut ordered = Vec::with_capacity(nodes.len());
    for chunk in nodes.chunks(resources.workers()) {
        if gate.is_requested() {
            return Err(StopCode::Stopped);
        }
        thread::scope(|scope| {
            let mut tasks = Vec::with_capacity(chunk.len());
            for node in chunk {
                tasks.push(
                    thread::Builder::new()
                        .spawn_scoped(scope, || inspect(node))
                        .map_err(|_| StopCode::Full)?,
                );
            }
            // The original slice, not completion time, determines submission order.
            for task in tasks {
                ordered.push(task.join().map_err(|_| StopCode::Rejected)??);
            }
            Ok(())
        })?;
    }
    if gate.is_requested() {
        return Err(StopCode::Stopped);
    }
    Ok(ordered)
}

impl HostPort {
    /// Validate and enqueue a complete synthetic plan, never start or approve it.
    /// Clones share a single planning slot; the emergency path never needs it.
    pub fn submit_plan(
        &self,
        nodes: &[Node],
        resources: Resources,
    ) -> Result<Vec<Planned>, StopCode> {
        if self.stop.is_requested() {
            return Err(StopCode::Stopped);
        }
        let _slot = self.stop.planning.try_lock().map_err(|_| StopCode::Full)?;
        let started = Instant::now();
        let routes = validate_ordered(nodes, resources, &self.stop.emergency, Node::validate)?;
        #[cfg(test)]
        self.stop.hooks.hit(Point::Planned);
        if self.stop.is_requested() {
            return Err(StopCode::Stopped);
        }
        let requests = nodes.iter().map(|n| n.request).collect();
        let (tx, rx) = sync_channel(1);
        enqueue(&self.tx, &self.stop, Command::Plan(requests, started, tx))?;
        let jobs = self.stop.receive(rx)??;
        Ok(jobs
            .into_iter()
            .zip(nodes)
            .zip(routes)
            .map(|((job, node), fallback)| Planned {
                job,
                role: node.primary.role,
                fallback,
            })
            .collect())
    }
}

impl Session {
    // One owner command: no other submit/start can interleave with preflight
    // and admission. Stop remains out of band and drains any accepted prefix.
    pub(super) fn admit(
        &mut self,
        requests: Vec<HostRequest>,
        started: Instant,
        stop: &SharedStop,
    ) -> Result<Vec<Job>, StopCode> {
        if requests.is_empty()
            || requests.len() > PLAN_LIMIT
            || started.elapsed() >= RESPONSE_TIMEOUT
        {
            return Err(StopCode::Rejected);
        }
        let mut ids = BTreeSet::new();
        for r in &requests {
            if !r.valid()
                || r.priority != requests[0].priority
                || !ids.insert(r.id)
                || self.requests.contains(&r.id)
            {
                return Err(StopCode::Rejected);
            }
        }
        if requests.len() > self.supervisor.normal_slots()
            || self.requests.len() + requests.len() > REQUEST_LIMIT
        {
            return Err(StopCode::Full);
        }
        let mut jobs = Vec::with_capacity(requests.len());
        for r in requests {
            match self.host(HostCommand::Submit(r), stop) {
                HostResponse::Submitted(job) => jobs.push(job),
                _ => {
                    // A failure after preflight must not leave a runnable prefix.
                    stop.request();
                    return Err(StopCode::Stopped);
                }
            }
        }
        Ok(jobs)
    }
}

#[cfg(test)]
mod tests;
