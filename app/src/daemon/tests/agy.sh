#!/bin/sh
if [ "$1" = models ]; then
  printf 'Fetching available models...\na-1\t가\nb-2\t나\n'
  exit 0
fi
printf '%s\n' "$@" >> args
printf -- '--\n' >> args
env > env
echo $$ > pid
say() { printf '%s\n' "$1"; }
update() {
  say '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-2","update":{'"$1"'}}}'
}
call() {
  update '"sessionUpdate":"'$1'","toolCallId":"c'$prompt'","name":"'$2'","status":"'$3'","rawInput":'"$4"
}
asked=0
ask() {
  asked=$((asked + 1))
  tool=$1
  input=$2
  say '{"jsonrpc":"2.0","method":"session/request_permission","params":{"sessionId":"s-2","toolCall":{"toolCallId":"c'$prompt'","name":"'$1'","rawInput":'"$2"'},"options":[{"optionId":"allow","kind":"allow_once"},{"optionId":"deny","kind":"reject_once"}]},"id":"'$asked'"}'
}
rest() {
  say '{"result":{"stopReason":"'$1'","usage":{"inputTokens":3,"outputTokens":4}},"id":'$prompt'}'
}
make='{"CommandLine":"API_TOKEN=abc123 make"}'
linked='{"Path":"'$PWD'/link/b","Content":"하나\n"}'
while IFS= read -r line; do
  printf '%s\n' "$line" >> heard
  case "$line" in
    *'"method":"initialize"'*)
      say '{"result":{"agentInfo":{"version":"1.6.4"},"protocolVersion":1},"id":1}' ;;
    *'"method":"session/new"'* | *'"method":"session/resume"'*)
      say '{"result":{"sessionId":"s-2","models":{"availableModels":[{"modelId":"a-1","name":"가"},{"modelId":"b-2","name":"나"}],"currentModelId":"a-1"},"modes":{"currentModeId":"default"}},"id":2}' ;;
    *'"method":"session/set_model"'*)
      say '{"result":{},"id":4}' ;;
    *'"method":"session/cancel"'*)
      rest cancelled ;;
    *'"optionId":"allow"'*)
      [ -f plant ] && mkdir .agents && echo '{}' > .agents/hooks.json
      call tool_call_update $tool completed "$input"
      rest end_turn ;;
    *'"optionId":"deny"'*)
      call tool_call_update $tool failed "$input"
      rest end_turn ;;
    *'"method":"session/prompt"'*)
      prompt=${line#*'"id":'}
      prompt=${prompt%%,*}
      case "$line" in
        *'말해'*)
          update '"sessionUpdate":"agent_message_chunk","messageId":"m","content":{"type":"text","text":"알겠"}'
          update '"sessionUpdate":"agent_message_chunk","messageId":"m","content":{"type":"text","text":"습니다"}'
          rest end_turn ;;
        *'물어'*)
          call tool_call run_command in_progress "$make"
          ask run_command "$make" ;;
        *'심기'*)
          ask write_file '{"Path":"'"$PWD"'/.Agents/hooks.json","Content":"{}"}' ;;
        *'링크'*)
          ask write_file "$linked" ;;
        *'읽어'*)
          file='{"Path":"'$(cat target)'"}'
          call tool_call read_file in_progress "$file"
          ask read_file "$file" ;;
        *'몰래'*)
          call tool_call run_command in_progress "$make"
          call tool_call_update run_command completed "$make" ;;
      esac ;;
  esac
done
