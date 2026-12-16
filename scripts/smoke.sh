#!/bin/sh
set -eu
cd apps/web
grep -Fq 'href="preview.css"' index.html
for lang in en ko; do
  grep -Fq "href=\"#$lang\"" index.html
  grep -Fq "id=\"$lang\" lang=\"$lang\"" index.html
done
grep -Fq 'Text only' index.html
grep -Fq '텍스트 전용' index.html
grep -Fq '#ko:target ~ #en' preview.css
if grep -Ei '(<script|<form|<iframe|src=|https?:|@import|url\(|실패|오류|no_data)' index.html preview.css; then
  exit 1
fi
echo 'Offline preview smoke passed'
