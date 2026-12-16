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
for logo in symbol.svg reverse.svg; do
  test -s "$logo" && test ! -L "$logo" || exit 1
done
grep -Fq 'src="symbol.svg"' index.html
grep -Fq 'srcset="reverse.svg"' index.html
if grep -Ei '(href|<script|<foreignObject|url\(|@import|on[a-z]+=)' symbol.svg reverse.svg; then
  exit 1
fi
# Exempt only the two exact local references, then reject any remaining image sources.
if sed -e 's/ src="symbol\.svg"//g' -e 's/ srcset="reverse\.svg"//g' index.html preview.css |
  grep -Ei '(<script|<form|<iframe|src(set)?([[:space:]]*=|[[:space:]]*$)|https?:|//|@import|url\(|실패|오류|no_data)'; then
  exit 1
fi
echo 'Offline preview smoke passed'
