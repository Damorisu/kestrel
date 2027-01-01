#!/bin/sh
case "$PWD" in
  */.kestrel/desk)
    printf '%s' "$PWD" > "$HOME/work/일감/where"
    cd "$HOME/work/일감" || exit 1 ;;
esac
printf '%s\n' "$@" >> args
printf -- '--\n' >> args
env > env
echo $$ > pid
[ -f stubborn ] && trap '' TERM
say() { printf '%s\n' "$1"; }
tools=Bash
case " $* " in
  *' --tools  '*) tools=mcp__kestrel__save_organized_note ;;
  *' --tools Read,Grep,Glob,WebFetch,WebSearch '*) [ -f greedy ] || tools=Read ;;
esac
init() {
  say '{"type":"system","subtype":"init","session_id":"s-1","tools":["'$tools'"],"model":"synthetic-1","permissionMode":"default"}'
}
make='{"command":"API_TOKEN=abc123 make"}'
calls=0
call() {
  calls=$((calls + 1))
  say '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t'$calls'","name":"'$1'","input":'"$2"'}]}}'
}
asked=0
check() {
  asked=$((asked + 1))
  say '{"type":"control_request","request_id":"h-'$1-$asked'","request":{"subtype":"hook_callback","callback_id":"kestrel","input":{"cwd":"'"$PWD"'","tool_name":"'$2'","tool_input":'"$3"',"tool_use_id":"t'$calls'"}}}'
}
ask() {
  asked=$((asked + 1))
  request=$1-$asked
  say '{"type":"control_request","request_id":"'$request'","request":{"subtype":"can_use_tool","tool_name":"'$2'","tool_use_id":"t'$calls'","input":'"$3"'}}'
}
output='끝 ghp_0123456789abcdef'
[ -f lines ] && output="첫 줄\\n$output\\n\\n"
finish() {
  say '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t'$calls'","is_error":'${1:-false}',"content":"'"$output"'"}]}}'
  rest
}
rest() {
  say '{"type":"result","subtype":"success","is_error":false,"duration_ms":5,"usage":{"input_tokens":3,"output_tokens":4}}'
}
spend() {
  say '{"type":"assistant","message":{"id":"m-1","content":[],"usage":{"input_tokens":90,"output_tokens":10}}}'
}
behind() {
  say '{"type":"system","subtype":"background_tasks_changed","tasks":['$1']}'
}
version=2.1.0
[ -f old ] && version=2.0.0
while IFS= read -r line; do
  printf '%s\n' "$line" >> heard
  case "$line" in
    *'"subtype":"initialize"'*)
      [ -f silent ] && continue
      say '{"type":"control_response","response":{"subtype":"success","request_id":"greet","response":{"claude_code_version":"'$version'","current_permission_mode":"default"}}}' ;;
    *'"subtype":"interrupt"'*)
      [ -f deaf ] && continue
      [ -f curious ] && { ask late Bash "$make"; continue; }
      [ -f spends ] && spend
      say '{"type":"result","subtype":"error_during_execution","is_error":true,"duration_ms":5}' ;;
    *'"request_id":"h-run-'*)
      ask r-1 Bash "$make" ;;
    *'"request_id":"h-read-'*'"permissionDecision":"ask"'*)
      ask r-1 Read "$file" ;;
    *'"request_id":"h-wait-'*) ;;
    *'"request_id":"h-back-'*)
      ask r-1 Bash "$make"
      until [ -f withdraw ]; do sleep 0.01; done
      say '{"type":"control_cancel_request","request_id":"'$request'"}'
      finish true ;;
    *'"request_id":"h-many-'*)
      for one in a b c d e f g h i j k l; do ask many-$one Bash "$make"; done ;;
    *'"request_id":"many-'*) ;;
    *'"request_id":"h-hasty-'*)
      ask r-1 Bash "$make"
      rest ;;
    *'"request_id":"h-long-'*)
      ask r-1 Write "$long" ;;
    *'"type":"control_response"'*'"behavior":"deny"'*)
      finish true ;;
    *'"type":"control_response"'*)
      finish ;;
    *'말해'*)
      init
      say '{"type":"assistant","message":{"id":"m-2","content":[{"type":"text","text":"알겠습니다"}],"usage":{"input_tokens":2,"output_tokens":1}}}'
      rest ;;
    *'노트시험'*)
      init
      {
        cat requests
        until [ -f end ]; do
          if [ -f more ]; then
            mv more sent
            cat sent
          fi
          if [ -f cancel ]; then
            cat cancel
            break
          fi
          sleep 0.02
        done
        until [ -f end ]; do sleep 0.02; done
      } | ./kestrel --ignored --exact daemon::tests::tools::mcp_child --nocapture > replies
      rest ;;
    *'줄줄'*)
      init ;;
    *'많이'*)
      init
      spend
      call Bash "$make"
      check wait Bash "$make" ;;
    *'헛수고'*)
      init
      say '{"type":"result","subtype":"error_max_turns","is_error":true,"duration_ms":5,"usage":{"input_tokens":90,"output_tokens":10}}' ;;
    *'스스로'*)
      init
      rest
      init
      say '{"type":"assistant","message":{"id":"m-4","content":[{"type":"text","text":"이어서"}]}}'
      ;;
    *'늦게'*)
      init
      rest
      say '{"type":"assistant","message":{"id":"m-3","content":[{"type":"text","text":"덧붙임"}]}}' ;;
    *'물어'*)
      init
      call Bash "$make"
      check run Bash "$make" ;;
    *'거둬'*)
      init
      call Bash "$make"
      check back Bash "$make" ;;
    *'읽어'*)
      init
      file='{"file_path":"'$(cat target)'"}'
      call Read "$file"
      check read Read "$file" ;;
    *'찾아'*)
      init
      call Grep '{"pattern":"x"}'
      check find Grep '{"pattern":"x"}' ;;
    *'쏟아'*)
      init
      n=0
      while [ $n -lt 1000 ]; do
        n=$((n + 1))
        say '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"n'$n'","name":"Bash","input":'"$make"'}]}}'
      done
      call Bash "$make"
      check run Bash "$make" ;;
    *'몰래'*)
      init
      call Read '{"file_path":"a"}'
      finish ;;
    *'귀 막아'*)
      init
      exec <&-
      check run Bash "$make"
      sleep 0.3
      check run Bash "$make"
      sleep 5 ;;
    *'여럿'*)
      init
      call Bash "$make"
      check many Bash "$make" ;;
    *'성급'*)
      init
      call Bash "$make"
      check hasty Bash "$make" ;;
    *'길게'*)
      init
      long='{"file_path":"/합성/a","content":"'$(printf '%040000d' 0)'"}'
      call Write "$long"
      check long Write "$long" ;;
    *'뒤에서'*)
      init
      behind '{"task_id":"b1"}'
      rest ;;
    *'버텨'*)
      init
      call Bash "$make"
      check wait Bash "$make" ;;
    *'죽어'*)
      init
      set -m
      ( exec >&-; sleep 0.1; echo 'boom' >&2 ) &
      exit 3 ;;
  esac
done
[ -f stubborn ] && ask late Bash "$make"
while [ -f stubborn ]; do sleep 0.1; done
