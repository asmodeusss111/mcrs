"""The bot of ../translation-776/bot.py, with a delay of 200 ms before each keep_alive answer.

usage: python3 -I slow_bot.py PORT PROTOCOL PACKETS_JSON OUT_CAP NAME SECONDS
"""
import importlib
import os
import sys
import time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "translation-776"))
bot = importlib.import_module("bot")


class SlowBot(bot.Bot):
    def handle(self, packet, known_packs):
        if self.name_of(packet)[0] == "keep_alive":
            time.sleep(0.2)
        super().handle(packet, known_packs)


bot.Bot = SlowBot
bot.main()
