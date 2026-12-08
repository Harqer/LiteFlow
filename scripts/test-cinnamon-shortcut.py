#!/usr/bin/env python3
import importlib.util
from pathlib import Path
import unittest
from unittest.mock import patch

spec=importlib.util.spec_from_file_location("cinnamon",Path(__file__).with_name("configure-cinnamon-shortcut.py"))
mod=importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

class ShortcutTests(unittest.TestCase):
    def setUp(self):
        self.settings={(mod.ROOT,"custom-list"):["custom0"],
                       (mod.schema("custom0"),"binding"):["F7"],
                       (mod.schema("custom0"),"command"):"other-app"}
        self.writes=[]
    def fake(self,op,schema,*args):
        if op=="list-recursively": return ""
        key=(schema,args[0])
        if op=="get": return repr(self.settings.get(key,[]))
        if op=="set":
            self.writes.append(key)
            self.settings[key]=mod.value(args[1])
            return ""
        raise AssertionError(op)
    def test_preserve_and_repeat(self):
        with patch.object(mod,"run",self.fake):
            mod.configure("/home/user/.local/bin/liteflow-toggle")
            mod.configure("/home/user/.local/bin/liteflow-toggle")
        self.assertEqual(self.settings[(mod.ROOT,"custom-list")],["custom0","custom1"])
        self.assertEqual(self.settings[(mod.schema("custom0"),"binding")],["F7"])
        self.assertEqual(self.settings[(mod.schema("custom1"),"binding")],["F8"])
    def test_conflict_no_write(self):
        self.settings[(mod.schema("custom0"),"binding")]=["F8"]
        with patch.object(mod,"run",self.fake):
            with self.assertRaisesRegex(RuntimeError,"already belongs"):
                mod.configure("/home/user/.local/bin/liteflow-toggle")
        self.assertEqual(self.writes,[])
if __name__=="__main__": unittest.main()
