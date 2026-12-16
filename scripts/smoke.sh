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
grep -Fq "img-src 'self';" index.html
grep -Fq 'media="(prefers-color-scheme: dark)" srcset="reverse.svg"' index.html
grep -Fq 'src="symbol.svg"' index.html
grep -Fq '@media (prefers-color-scheme: dark)' preview.css
for size in 16 32; do
  grep -Fq "sizes=\"${size}x${size}\" href=\"${size}x${size}.png\"" index.html
done
for file in index.html preview.css symbol.svg reverse.svg 16x16.png 32x32.png; do
  test -s "$file"
  grep -Fq "apps/web/$file" ../../.github/workflows/preview.yml
done
if grep -Ei '(href|<script|<foreignObject|url\(|@import|on[a-z]+=)' symbol.svg reverse.svg; then
  exit 1
fi
if sed -e 's/src="symbol\.svg"//g' -e 's/srcset="reverse\.svg"//g' index.html preview.css |
  grep -Ei '(<script|<form|<iframe|src(set)?[[:space:]]*=|https?:|//|@import|url\(|실패|오류|no_data)'; then
  exit 1
fi
echo 'Offline preview smoke passed'
