"""Prints the player list packets of a capture of ../translation-776/bot.py.

usage: python3 -I report.py PACKETS_JSON CAP

Each line is the time in seconds after the start of the capture, the packet name and its
decoded fields: player_info_update, player_info_remove, player_chat, system_chat (the
translation keys of the joined and left lines), add_entity of a player, remove_entities and
tab_list.
"""
import json
import struct
import sys
import uuid

PLAY = 4
ACTIONS = ["add", "chat", "mode", "listed", "latency", "display", "order", "hat"]


def varint(data, pos):
    value = shift = 0
    while True:
        byte = data[pos]
        pos += 1
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return value, pos
        shift += 7


def string(data, pos):
    length, pos = varint(data, pos)
    return data[pos : pos + length].decode(), pos + length


def short_id(data, pos):
    return str(uuid.UUID(bytes=bytes(data[pos : pos + 16])))[:8], pos + 16


def info_update(body):
    actions = [ACTIONS[i] for i in range(8) if body[0] >> i & 1]
    count, pos = varint(body, 1)
    entries = []
    for _ in range(count):
        who, pos = short_id(body, pos)
        fields = []
        for action in actions:
            if action == "add":
                name, pos = string(body, pos)
                props, pos = varint(body, pos)
                for _ in range(props):
                    _, pos = string(body, pos)
                    _, pos = string(body, pos)
                    signed = body[pos]
                    pos += 1
                    if signed:
                        _, pos = string(body, pos)
                fields.append("name=%s" % name)
            elif action == "chat":
                present = body[pos]
                pos += 1
                if present:
                    pos += 16 + 8
                    for _ in range(2):
                        length, pos = varint(body, pos)
                        pos += length
                fields.append("session=%s" % bool(present))
            elif action in ("mode", "latency", "order"):
                value, pos = varint(body, pos)
                fields.append("%s=%d" % (action, value))
            elif action in ("listed", "hat"):
                fields.append("%s=%s" % (action, bool(body[pos])))
                pos += 1
            elif action == "display":
                present = body[pos]
                pos += 1
                if present:
                    return "%s ... (display name present)" % ",".join(actions)
                fields.append("display=none")
        entries.append("%s{%s}" % (who, " ".join(fields)))
    return "[%s] %d: %s" % (",".join(actions), count, " ".join(entries))


def describe(name, body):
    if name == "player_info_update":
        return info_update(body)
    if name == "player_info_remove":
        count, pos = varint(body, 0)
        ids = []
        for _ in range(count):
            who, pos = short_id(body, pos)
            ids.append(who)
        return " ".join(ids)
    if name == "player_chat":
        _, pos = varint(body, 0)
        who, pos = short_id(body, pos)
        _, pos = varint(body, pos)
        signed = body[pos]
        pos += 1 + (256 if signed else 0)
        content, pos = string(body, pos)
        return "sender=%s signed=%s content=%r" % (who, bool(signed), content)
    if name == "system_chat":
        text = bytes(body).decode("latin-1")
        keys = [k for k in ("multiplayer.player.joined.renamed", "multiplayer.player.joined", "multiplayer.player.left") if k in text]
        return keys[0] if keys else None
    if name == "add_entity":
        entity, pos = varint(body, 0)
        who, pos = short_id(body, pos)
        kind, pos = varint(body, pos)
        return "id=%d uuid=%s type=%d" % (entity, who, kind)
    if name == "remove_entities":
        count, pos = varint(body, 0)
        ids = []
        for _ in range(count):
            entity, pos = varint(body, pos)
            ids.append(str(entity))
        return " ".join(ids)
    if name in ("tab_list", "login"):
        return ""
    return None


def main():
    packets = json.load(open(sys.argv[1]))["play/clientbound"]
    data = open(sys.argv[2], "rb").read()
    pos = 8
    while pos < len(data):
        micros, direction, state, _, length = struct.unpack_from(">QBBII", data, pos)
        pos += 18
        packet = data[pos : pos + length]
        pos += length
        if direction != 1 or state != PLAY:
            continue
        pid, start = varint(packet, 0)
        name = packets[pid][len("minecraft:") :]
        line = describe(name, packet[start:])
        if line is not None:
            print("%8.2f %s %s" % (micros / 1e6, name, line))


if __name__ == "__main__":
    main()
