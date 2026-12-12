#!/usr/bin/env python3
import importlib.util
from pathlib import Path
import unittest
import os
import subprocess
import tempfile
import shutil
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
            mod.configure("/home/user/.local/bin/parrotflow-toggle")
            mod.configure("/home/user/.local/bin/parrotflow-toggle")
        self.assertEqual(self.settings[(mod.ROOT,"custom-list")],["custom0","custom1"])
        self.assertEqual(self.settings[(mod.schema("custom0"),"binding")],["F7"])
        self.assertEqual(self.settings[(mod.schema("custom1"),"binding")],["F8"])
    def test_legacy_f8_migration(self):
        self.settings[(mod.schema("custom0"),"binding")]=["F8"]
        self.settings[(mod.schema("custom0"),"command")]="/home/user/.local/bin/liteflow-toggle"
        with patch.object(mod,"run",self.fake):
            mod.configure("/home/user/.local/bin/parrotflow-toggle")
        self.assertEqual(self.settings[(mod.ROOT,"custom-list")],["custom0"])
        self.assertEqual(self.settings[(mod.schema("custom0"),"command")],"/home/user/.local/bin/parrotflow-toggle")
    def test_conflict_no_write(self):
        self.settings[(mod.schema("custom0"),"binding")]=["F8"]
        with patch.object(mod,"run",self.fake):
            with self.assertRaisesRegex(RuntimeError,"already belongs"):
                mod.configure("/home/user/.local/bin/parrotflow-toggle")
        self.assertEqual(self.writes,[])
class InstallerDispatchTests(unittest.TestCase):
    def test_cinnamon_with_xfce_tools_installed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            scripts=root/"scripts"
            scripts.mkdir()
            source=Path(__file__).parent
            shutil.copy2(source/"install-desktop-controls",scripts)
            for filename in ("parrotflow-toggle","parrotflow-rust-daemon"):
                (scripts/filename).write_text("#!/bin/sh\n")
            (scripts/"configure-cinnamon-shortcut.py").write_text(
                "import sys\nprint('Cinnamon backend:', sys.argv[1])\n")
            mocks=root/"mocks"
            mocks.mkdir()
            for name,content in (
                ("xfconf-query","#!/bin/sh\necho 'Wrong desktop backend' >&2\nexit 99\n"),
                ("pgrep","#!/bin/sh\nexit 1\n")):
                p=mocks/name
                p.write_text(content)
                p.chmod(0o755)
            home=root/"home"
            home.mkdir()
            env=dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(home/".config"),
                     XDG_STATE_HOME=str(home/".local/state"),
                     XDG_CURRENT_DESKTOP="X-Cinnamon", DISPLAY=":99",
                     PATH=str(mocks)+":"+os.environ["PATH"])
            result=subprocess.run(["bash",str(scripts/"install-desktop-controls")],
                                  env=env,text=True,capture_output=True)
            self.assertEqual(result.returncode,0,result.stdout+result.stderr)
            self.assertIn("Cinnamon backend:",result.stdout)
            self.assertTrue((home/".local/bin/parrotflow-toggle").is_file())

if __name__=="__main__": unittest.main()
