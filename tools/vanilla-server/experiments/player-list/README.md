# Player list

The inputs of the experiments of `docs/spec/player-list.md`. Run them from this directory with
`MINECRAFT_EULA=true`. Each run starts the 26.4 server in offline mode with the scripted clients of
`../translation-776/bot.py`.

## PLIST-E1

    BOT_PORT=25881 ./run.sh OUT dimensions

The bot `Obs` joins and moves to the Nether. The vanilla client `Recorder` of
`tools/vanilla-client` joins in the Overworld with `client-input.txt`. The bot `Bot` joins,
becomes an operator and moves to the End. `actions-bot.txt` makes `Bot` send the chat message
`hi`, the commands `say hey` and `msg Recorder psst` as `chat_command`, and three
`client_information` packets: the hat bit on, another bit on, the hat bit off. `Recorder` sends
`hello` and `/msg Bot hey`. The console sets `Bot` to spectator mode. The bot `Tmp` joins for
6 seconds. The run lasts 90 seconds, then the server stops.

The log of the vanilla client is `OUT/client.out`; its chat lines contain `[CHAT]`. List the
player list packets of a bot with

    python3 -I report.py ../../../../assets/mcrs/protocol_translation/778/packets.json OUT/Obs.cap

## PLIST-E2

    BOT_PORT=25883 ./run.sh OUT cap

`Obs` joins and moves to the Nether. It is `slow_bot.py`, which waits 200 ms before each answer
to `keep_alive`. Then 85 bots `B01` to `B85` join, each for 40 seconds. The player limit is 100.

## PLIST-E3

    BOT_PORT=25885 INJECT_PORT=25886 NO_TEE=1 CLIENT_SECONDS=100 \
        CLIENT_INPUT=$PWD/client-inject-input.txt INJECT=$PWD/inject-entry.txt \
        ../translation-776/run.sh 26.4 commands-inject.txt OUT

The vanilla client joins through the injector of `../translation-776/inject.py`. Its chat
markers make the injector send the frames of `inject-entry.txt`:

- `ghost`: `add_entity` of a player with a UUID that has no entry;
- `known`: `player_info_update` with all eight actions for a second UUID, then `add_entity` of a
  player with that UUID;
- `update`: `player_info_update` with only the game mode action for a third UUID that has no
  entry.

The log of the client is `OUT/client.out`.

## PLIST-E4

    BOT_PORT=25887 ./run.sh OUT renamed

The world starts with `usercache.json`. It holds the name `OldBot` for the UUID of `Bot`, and the
name `TMP` for the UUID of `Tmp`. `Obs` joins. Then `Bot` and `Tmp` join, one after the other,
each for 6 seconds.

## PLIST-E5

    BOT_PORT=25891 ./run.sh OUT duplicate

`Obs` joins and moves to the Nether. `Bot` joins for 30 seconds. 3 seconds later, a second bot
with the name `Bot` joins, and its capture is `OUT/Bot-2.cap`.
