"""Tests of the table of models, and of what install.py does for each."""

from __future__ import annotations

import re
import unittest
from pathlib import Path

from test_install import OTHERS, Case, tree

import kashkol_models
from kashkol_models import CORTEX_A7, CORTEX_A9, CORTEX_A53
from kashkol_package import PACKAGE_NOTE, Problem

KINDLE = Path(__file__).resolve().parents[1]


class Installing(Case):
    def test_an_experimental_model_needs_its_exact_name(self) -> None:
        self.built_for("cortex-a53")
        self.kindle.model_code = "2BJ"
        plan = self.install()
        self.assertIn("Paperwhite 5 (2021) (EXPERIMENTAL", plan)
        self.assertIn('--model "Paperwhite 5 (2021)"', plan)
        for name in (None, "Paperwhite 5", "Paperwhite 4 (2018)"):
            with self.assertRaises(Problem, msg=str(name)):
                self.install(yes=True, model=name)
        self.assertEqual(tree(self.root), OTHERS)
        self.install(yes=True, model="Paperwhite 5 (2021)")
        self.assertIn("kashkol/bin/kashkol", tree(self.root))

    def test_colour_needs_its_name_and_the_old_ones_are_refused(self) -> None:
        self.built_for("cortex-a53")
        self.kindle.model_code = "3H2"
        with self.assertRaisesRegex(Problem, "Colorsoft"):
            self.install(yes=True)
        self.kindle.model_code = "0F"
        with self.assertRaisesRegex(Problem, "Touch"):
            self.install(yes=True, model="Colorsoft (2024)")
        self.assertEqual(tree(self.root), OTHERS)
        self.kindle.model_code = "3H2"
        self.install(yes=True, model="Colorsoft (2024)")
        self.assertIn("kashkol/bin/kashkol", tree(self.root))

    def test_a_model_that_cannot_be_read_is_never_guessed(self) -> None:
        self.kindle.model_code = None
        with self.assertRaisesRegex(Problem, "Voyage"):
            self.install()
        with self.assertRaises(Problem):
            self.install(yes=True, model="Voyage")
        self.built_for("cortex-a9")
        self.install(yes=True, model="Voyage (2014)")
        self.assertIn("kashkol/bin/kashkol", tree(self.root))

    def test_a_package_for_another_processor_is_refused(self) -> None:
        self.built_for("cortex-a53")
        with self.assertRaisesRegex(Problem, "needs the cortex-a9"):
            self.install(yes=True)
        self.built_for("cortex-a9")
        self.kindle.model_code = "2BJ"
        with self.assertRaisesRegex(Problem, "needs the cortex-a53"):
            self.install(yes=True, model="Paperwhite 5 (2021)")
        # One that names none is from the first betas, for the Paperwhite 4.
        (self.package / PACKAGE_NOTE).unlink()
        with self.assertRaisesRegex(Problem, "Paperwhite 4 only"):
            self.install(yes=True, model="Paperwhite 5 (2021)")
        self.assertEqual(tree(self.root), OTHERS)


class Table(unittest.TestCase):
    def test_the_app_knows_the_same_models(self) -> None:
        source = (KINDLE / "crates/kashkol/src/device/model.rs").read_text()
        table = source[
            source.index("const MODELS") : source.index("];", source.index("const MODELS"))
        ]
        found = {}
        for block in table.split("Model {")[1:]:
            ids = re.search(r"ids: &\[([^\]]*)\]", block)
            name = re.search(r'name: "([^"]+)"', block)
            assert ids is not None and name is not None, block
            numbers = frozenset(int(word, 16) for word in re.findall(r"0x[0-9A-F]+", ids[1]))
            found[name[1]] = (numbers, "tested: true" in block)
        ours = {m.name: (frozenset(m.ids), m.tested) for m in kashkol_models.MODELS}
        self.assertEqual(ours, found)

    def test_each_model_has_one_processor_and_its_codes_read_back(self) -> None:
        groups = {g: [m.name for m in kashkol_models.models_of(g)] for g in kashkol_models.GROUPS}
        self.assertEqual(groups[CORTEX_A7], ["Oasis 3 (2019)", "Oasis 2 (2017)"])
        self.assertEqual((len(groups[CORTEX_A9]), len(groups[CORTEX_A53])), (8, 11))
        for model in kashkol_models.MODELS:
            for number in model.ids:
                code = kashkol_models.serial_code(number)
                self.assertEqual(kashkol_models.model_of(code), model, code)


if __name__ == "__main__":
    unittest.main()
