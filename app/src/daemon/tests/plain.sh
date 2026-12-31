#!/bin/sh
printf '%s\n' "$@" >> args
printf -- '--\n' >> args
env > env
echo $$ > pid
text="$(cat) $*"
printf '%s\n' "$text" >> heard
case "$text" in
  *'말해'*)
    printf '\033[1m알겠습니다\033[0m\nTOKEN=abcdef0123456789\n' ;;
  *'천천히'*)
    printf '하나\n'
    until [ -f continue ]; do sleep 0.02; done
    printf '둘\n' ;;
  *'열쇠'*)
    printf -- '-----BEGIN %s-----\n' 'PRIVATE KEY'
    sleep 0.7
    printf 'c3ludGhldGlj\n-----END %s-----\n끝\n' 'PRIVATE KEY' ;;
  *'남겨'*)
    (trap '' TERM; exec sleep 30) > /dev/null 2>&1 &
    echo $! > left ;;
  *'쥐어'*)
    (trap '' TERM; exec sleep 30) &
    echo $! > held ;;
  *'버텨'*)
    echo 시작
    exec sleep 30 ;;
  *'정리'*)
    trap 'sleep 0.1; echo 정리 > tidied; exit 0' TERM
    echo 시작
    while :; do sleep 0.02; done ;;
  *'쏟아'*)
    yes 0123456789abcde | head -n 70000
    printf '마지막' ;;
  *'죽어'*)
    echo 'boom API_TOKEN=abcdef0123456789' >&2
    exit 3 ;;
esac
