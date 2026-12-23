//! Canonical little endian frames. CRC32C detects accidents, not forgery.
use super::*;
pub const ROW: usize = 208;
pub(super) fn crc(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = (c >> 1) ^ if c & 1 == 1 { 0x82f63b78 } else { 0 }
        }
    }
    !c
}
fn finish(mut v: Vec<u8>, n: usize) -> Vec<u8> {
    v.resize(n - 4, 0);
    v.extend(crc(&v).to_le_bytes());
    v
}
fn take<const N: usize>(s: &mut &[u8]) -> Option<[u8; N]> {
    let (a, b) = s.split_at_checked(N)?;
    *s = b;
    a.try_into().ok()
}
macro_rules! get {
    ($s:ident,$t:ty) => {
        <$t>::from_le_bytes(take(&mut $s)?)
    };
}
macro_rules! put {($v:ident,$($x:expr),+)=>{{$($v.extend(($x).to_le_bytes());)+}}}
impl Mark {
    pub fn bytes(self) -> Vec<u8> {
        let mut v = self.3.to_vec();
        put!(v, self.0, self.1, self.2);
        v
    }
    pub fn new(id: Id, n: u64) -> Self {
        let mut v = b"HM04".to_vec();
        put!(v, id, n);
        Self(id, n, crc(&v), *b"HM04")
    }
    pub fn parse(mut s: &[u8]) -> Option<Self> {
        if s.len() != 32 || take::<4>(&mut s)? != *b"HM04" {
            return None;
        }
        let m = Self(get!(s, u128), get!(s, u64), get!(s, u32), *b"HM04");
        (m.0 != 0 && m.1 != 0 && m == Self::new(m.0, m.1)).then_some(m)
    }
}
impl Mode {
    pub fn bytes(self) -> Vec<u8> {
        finish(vec![b'M', 4, self as u8], 7)
    }
    pub fn parse(s: &[u8]) -> Self {
        if s.is_empty() {
            return Self::Missing;
        }
        if s.starts_with(b"M") && s.get(1).is_some_and(|n| *n != 4) {
            return Self::Foreign;
        }
        if s.len() != 7 || s[..2] != [b'M', 4] || s[3..] != crc(&s[..3]).to_le_bytes() {
            return Self::Broken;
        }
        match s[2] {
            1 => Self::Ax,
            2 => Self::Key,
            _ => Self::Other,
        }
    }
}
impl Line {
    fn frame(&self, id: Id) -> Vec<u8> {
        let mut v = b"HR04".to_vec();
        put!(v, ROW as u16, id, self.seq, self.run, self.item);
        use Event::*;
        match &self.event {
            Start(prev) => {
                v.push(1);
                if let Some((o, Stamp(Boot(boot), Elapsed(at)))) = prev {
                    v.push(1);
                    put!(v, o.archive, u8::from(o.had_book), *boot, *at);
                    if let Some(m) = o.old {
                        v.push(1);
                        v.extend(m.bytes())
                    }
                }
            }
            Header => v.push(2),
            Before(Some(d)) => {
                v.push(3);
                put!(
                    v,
                    d.process.pid.unwrap_or(0),
                    d.process.started.unwrap_or_default().seconds,
                    d.process.started.unwrap_or_default().micros,
                    d.kind,
                    d.pieces,
                    d.attempted,
                    d.reason as u8,
                    d.app.len() as u8
                );
                v.extend(d.app.as_bytes())
            }
            Before(None) => v.push(4),
            Result(o) => {
                v.push(5);
                v.push(*o as u8)
            }
            Close(Some(t)) => {
                v.push(6);
                put!(v, *t)
            }
            Close(None) => v.push(7),
            Erase => v.push(8),
            Late => v.push(9),
            Summary {
                from,
                to,
                known,
                erased,
            } => {
                v.push(10);
                put!(v, *from, *to, *known, *erased)
            }
        }
        v.resize(ROW - 9, 0);
        put!(v, self.build, self.mode);
        finish(v, ROW)
    }
    pub fn seal(&mut self, id: Id) {
        self.raw = self.frame(id)
    }
    pub fn parse(id: Id, raw: &[u8]) -> Option<Self> {
        if raw.len() != ROW {
            return None;
        }
        let mut s = raw;
        if take::<4>(&mut s)? != *b"HR04" || get!(s, u16) as usize != ROW || get!(s, u128) != id {
            return None;
        }
        let seq = get!(s, u64);
        let run = get!(s, u128);
        let item = get!(s, u128);
        let event = match get!(s, u8) {
            1 => Event::Start(match get!(s, u8) {
                0 => None,
                1 => {
                    let archive = get!(s, u128);
                    let had_book = get!(s, u8) == 1;
                    let stamp = Stamp(Boot(get!(s, u128)), Elapsed(get!(s, u64)));
                    let old = match get!(s, u8) {
                        0 => None,
                        1 => {
                            let magic = take::<4>(&mut s)?;
                            Some(Mark(get!(s, u128), get!(s, u64), get!(s, u32), magic))
                        }
                        _ => return None,
                    };
                    Some((
                        Reference {
                            archive,
                            had_book,
                            old,
                        },
                        stamp,
                    ))
                }
                _ => return None,
            }),
            2 => Event::Header,
            3 => {
                let process = Process {
                    pid: Some(get!(s, u32)),
                    started: Some(Calendar {
                        seconds: get!(s, u64),
                        micros: get!(s, u32),
                    }),
                };
                let kind = get!(s, u16);
                let pieces = get!(s, u32);
                let attempted = get!(s, u64);
                let reason = *[
                    Cause::Sleep,
                    Cause::Esc,
                    Cause::Button,
                    Cause::Menu,
                    Cause::Permission,
                    Cause::Unknown,
                ]
                .get(get!(s, u8) as usize)?;
                let n = get!(s, u8) as usize;
                let app = std::str::from_utf8(s.get(..n)?).ok()?.to_owned();
                let d = Details {
                    process,
                    kind,
                    pieces,
                    attempted,
                    reason,
                    app,
                };
                if !d.valid() {
                    return None;
                }
                Event::Before(Some(d))
            }
            4 => Event::Before(None),
            5 => Event::Result(
                *[Outcome::Unknown, Outcome::Known, Outcome::NotSent].get(get!(s, u8) as usize)?,
            ),
            6 => Event::Close(Some(get!(s, u64))),
            7 => Event::Close(None),
            8 => Event::Erase,
            9 => Event::Late,
            10 => Event::Summary {
                from: get!(s, u64),
                to: get!(s, u64),
                known: get!(s, u64),
                erased: get!(s, u64),
            },
            _ => return None,
        };
        let mut tail = &raw[ROW - 9..];
        let build = get!(tail, u32);
        let mode = get!(tail, u8);
        let l = Self {
            seq,
            run,
            item,
            event,
            raw: raw.to_vec(),
            build,
            mode,
        };
        (l.frame(id) == raw).then_some(l)
    }
}
impl Details {
    pub(super) fn valid(&self) -> bool {
        self.process.valid()
            && self.kind > 0
            && self.pieces > 0
            && self.attempted > 0
            && !self.app.is_empty()
            && self.app.len() <= 96
            && !self.app.contains('\0')
    }
}
