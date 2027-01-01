#!/bin/sh
case "$PWD" in */.kestrel/desk) cd "$HOME/work/일감" || exit 1 ;; esac
own=$CODEX_HOME/auth.json
printf '%s\n' "$@" >> args
printf -- '--\n' >> args
env > env
echo $$ > pid
ls -ld "$TMPDIR" > scratch
[ -f stubborn ] && trap '' TERM
spent=0
asked=6
say() { printf '%s\n' "$1"; }
tell() {
  say '{"method":"'$1'","params":{"threadId":"id-2","turnId":"'$turn'",'"$2"'}}'
}
item() { tell item/$1 '"item":{'"$2"',"status":"'$3'"}'; }
ask() {
  asked=$((asked + 1))
  say '{"id":'$asked',"method":"item/'$1'","params":{"threadId":"id-2","turnId":"'$turn'",'"$2"'}}'
}
rest() {
  spent=$((spent + 1))
  tell thread/tokenUsage/updated '"tokenUsage":{"total":{"inputTokens":'$((spent * 3))',"outputTokens":'$((spent * 4))'},"last":{"inputTokens":3,"outputTokens":4}}'
  tell turn/completed '"turn":{"id":"'$turn'","status":"'$1'"}'
}
finish() {
  [ "$1" = completed ] && doing=${done:-$doing}
  done=
  item completed "$doing" "$1"
  rest completed
}
enter() {
  waited=0
  until [ -f "$HOME/entered" ] || [ $waited -ge 60 ]; do
    waited=$((waited + 1))
    sleep 0.05
  done
  good=$(cat "$HOME/entered" 2> /dev/null)
  [ "$good" = true ] && echo '{}' > "$own"
  say '{"method":"account/login/completed","params":{"loginId":"l-1","success":'${good:-false}'}}'
}
make="/bin/zsh -c 'API_TOKEN=abc123 make'"
while IFS= read -r line; do
  printf '%s\n' "$line" >> heard
  case "$line" in
    *'"method":"initialize"'*)
      say '{"id":1,"result":{"userAgent":"kestrel/0.177.4 (Mac OS 27.2.1; arm64)"}}' ;;
    *'"method":"config/read"'*)
      say '{"id":2,"result":{"config":{},"layers":[{"name":{"type":"sessionFlags"},"config":{"notify":[]}}]}}' ;;
    *'"method":"account/read"'*)
      account=null
      [ -f "$own" ] && account='{"type":"chatgpt"}'
      if [ -f "$HOME/unreached" ]; then
        say '{"id":3,"error":{"code":-32603,"message":"workspace routing discovery failed"}}'
      else
        say '{"id":3,"result":{"account":'$account',"requiresOpenaiAuth":true}}'
      fi ;;
    *'"method":"account/login/start"'*)
      say '{"id":4,"result":{"type":"chatgpt","loginId":"l-1","authUrl":"https://auth.openai.com/oauth/authorize?state=1"}}'
      if [ -f "$HOME/stuck" ]; then
        trap '' TERM
        echo $$ > "$HOME/stuck"
        while :; do sleep 0.1; done
      fi
      enter & ;;
    *'"method":"model/list"'*)
      say '{"id":5,"result":{"data":[{"model":"m-1","displayName":"하나","hidden":false},{"model":"m-0","displayName":"숨김","hidden":true}]}}' ;;
    *'"method":"thread/start"'* | *'"method":"thread/resume"'*)
      policy=on-request
      case "$line" in *'"approvalPolicy":"never"'*) policy=never ;; esac
      say '{"id":6,"result":{"thread":{"id":"id-2"},"model":"m-1","approvalPolicy":"'$policy'","approvalsReviewer":"user","activePermissionProfile":{"id":"kestrel"},"sandbox":{"type":"workspaceWrite","writableRoots":["'"$TMPDIR"'"],"networkAccess":false,"excludeSlashTmp":true},"instructionSources":[]}}' ;;
    *'"method":"thread/delete"'*)
      say '{"id":7,"result":{}}' ;;
    *'"method":"turn/interrupt"'*)
      rest interrupted ;;
    *'"decision":"accept"'* | *'"contentItems"'*'"success":true'*)
      finish completed ;;
    *'"contentItems"'*)
      finish failed ;;
    *'"decision":"decline"'*)
      finish declined ;;
    *'"method":"turn/start"'*)
      turn=${line#*'"id":'}
      turn=t-${turn%%,*}
      tell turn/started '"turn":{"id":"'$turn'"}'
      case "$line" in
        *'말해'*)
          item completed '"type":"agentMessage","id":"m-'$turn'","text":"알겠습니다"' completed
          rest completed ;;
        *'물어'*)
          doing='"type":"commandExecution","id":"c-'$turn'","command":"'"$make"'","cwd":"'"$PWD"'"'
          done=$doing',"aggregatedOutput":"API_TOKEN=abc123","exitCode":0'
          doing=$doing',"aggregatedOutput":null,"exitCode":null'
          item started "$doing" inProgress
          ask commandExecution/requestApproval '"itemId":"c-'$turn'","cwd":"'"$PWD"'","command":"'"$make"'"' ;;
        *'고쳐'*)
          doing='"type":"fileChange","id":"f-'$turn'","changes":'$(cat changes)
          item started "$doing" inProgress
          ask fileChange/requestApproval '"itemId":"f-'$turn'"' ;;
        *'몰래'*)
          doing='"type":"fileChange","id":"f-'$turn'","changes":'$(cat changes)
          item started "$doing" inProgress
          finish completed ;;
        *'셸에서'*)
          given='"tool":"run_in_user_shell","namespace":null,"arguments":{"command":"'$(cat errand)'","why":"필요해서"}'
          doing='"type":"dynamicToolCall","id":"o-'$turn'",'$given
          item started "$doing" inProgress
          ask tool/call '"callId":"o-'$turn'",'"$given"
          if [ -f fail ]; then
            rm fail
            until [ -s left ]; do sleep 0.05; done
            rest failed
          fi ;;
        *'들켜'*)
          given='"tool":"run_in_user_shell","namespace":null,"arguments":{"command":"touch came","why":""}'
          item started '"type":"dynamicToolCall","id":"o-'$turn'",'"$given" inProgress
          ask tool/call '"callId":"o-'$turn'",'"$given"
          until [ -f go ]; do sleep 0.01; done
          doing='"type":"fileChange","id":"f-'$turn'","changes":'$(cat changes)
          item started "$doing" inProgress
          item completed "$doing" completed ;;
        *'풀려'*)
          tell turn/completed '"turn":{"id":"'$turn'","status":"failed","error":{"message":"401","codexErrorInfo":"unauthorized"}}' ;;
      esac ;;
  esac
done
while [ -f stubborn ]; do sleep 0.05; done
