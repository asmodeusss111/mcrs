#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../.." && pwd)
bot="$here/../translation-776/bot.py"
[ -n "${1:-}" ] || { echo "usage: run.sh <output directory> dimensions|cap|renamed|duplicate" >&2; exit 2; }
mode=${2:-}
case "$mode" in dimensions | cap | renamed | duplicate) ;; *) echo "the second argument is dimensions, cap, renamed or duplicate" >&2; exit 2 ;; esac
out=$(mkdir -p "$1" && cd "$1" && pwd)
[ "${MINECRAFT_EULA:-}" = true ] || { echo "set MINECRAFT_EULA=true" >&2; exit 3; }
port=${BOT_PORT:-25881}
packets="$root/assets/mcrs/protocol_translation/778/packets.json"
jar=$(VANILLA_RELEASE=26.4 "$root/tools/vanilla-server/run.sh" fetch)
work="$out/server"
rm -rf "$work"; mkdir -p "$work"; cp "$jar" "$work/"
cd "$work"
echo eula=true >eula.txt
cat >server.properties <<P
online-mode=false
white-list=false
network-compression-threshold=-1
server-ip=127.0.0.1
server-port=$port
level-type=minecraft\:flat
generate-structures=false
view-distance=4
simulation-distance=4
spawn-protection=0
gamemode=creative
max-players=100
enforce-secure-profile=false
P
if [ "$mode" = renamed ]; then cp "$here/usercache.json" usercache.json; fi
rm -f in; mkfifo in
sleep 100000 >in & holder=$!
java -Xmx2G -jar server.jar nogui <in >server.log 2>&1 & server=$!
pids=()
trap 'kill $server $holder ${pids[@]+"${pids[@]}"} 2>/dev/null || true' EXIT
await_log() {
    local pattern=$1
    for _ in $(seq 480); do
        grep -q "$pattern" server.log && return 0
        kill -0 $server 2>/dev/null || { echo "the server exited before: $pattern" >&2; exit 4; }
        sleep 0.5
    done
    echo "no '$pattern' in server.log after 240 s" >&2; exit 6
}
console() { echo "$1" >in; sleep 0.5; }
join_bot() {
    local name=$1 seconds=$2 script=$bot
    shift 2
    if [ "$name" = Obs ] && [ "$mode" = cap ]; then script=$here/slow_bot.py; fi
    python3 -I "$script" "$port" 778 "$packets" "$out/$name.cap" "$name" "$seconds" "$@" >"$out/$name.out" 2>&1 &
    pids+=($!)
}
await_log "Done ("
join_bot Obs 240
await_log "Obs joined the game"
console "execute in minecraft:the_nether run tp Obs 0 64 0"
if [ "$mode" = duplicate ]; then
    join_bot Bot 30
    await_log "Bot joined the game"
    sleep 3
    python3 -I "$bot" "$port" 778 "$packets" "$out/Bot-2.cap" Bot 10 >"$out/Bot-2.out" 2>&1 &
    pids+=($!)
    sleep 12
elif [ "$mode" = renamed ]; then
    join_bot Bot 6
    await_log "Bot left the game"
    join_bot Tmp 6
    await_log "Tmp left the game"
elif [ "$mode" = cap ]; then
    for i in $(seq -w 1 85); do join_bot "B$i" 40; sleep 0.2; done
    await_log "B85 joined the game"
    sleep 5
    console list
    sleep 40
else
    started=$(date +%s)
    MINECRAFT_EULA=true VANILLA_RELEASE=26.4 "$root/tools/vanilla-client/run.sh" "localhost:$port" \
        "$here/client-input.txt" >"$out/client.out" 2>&1 &
    pids+=($!)
    await_log "Recorder joined the game"
    join_bot Bot 60 "$here/actions-bot.txt"
    await_log "Bot joined the game"
    console "op Bot"
    console "execute in minecraft:the_end run tp Bot 0 100 0"
    sleep 20
    console "gamemode spectator Bot"
    sleep 5
    join_bot Tmp 6
    await_log "Tmp left the game"
    sleep 5
    console list
    while [ $(($(date +%s) - started)) -lt 90 ]; do sleep 1; done
fi
echo stop >in
for _ in $(seq 120); do kill -0 $server 2>/dev/null || break; sleep 0.5; done
kill ${pids[@]+"${pids[@]}"} 2>/dev/null || true
