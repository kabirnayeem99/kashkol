"""The Kindle models Kashkol knows, and whether it may be installed on one.

Part of install.py and make_release.py, which need this file beside them.
kindle/crates/kashkol/src/device/model.rs has the same models for the app: a
test keeps the two together. Nothing here touches a Kindle.
"""

from __future__ import annotations

import dataclasses
import enum
from typing import Final

from kashkol_package import Problem

# The firmware the tested model was tried with.
TARGET_FIRMWARE: Final = "5.18.1"
# A serial number's model code is in this alphabet. There is no I and no O.
ALPHABET: Final = "0123456789ABCDEFGHJKLMNPQRSTUVWX"
# Older serial numbers start with one of these and name the model in hex.
HEX_SERIALS: Final = ("B", "9")
SERIAL_LENGTH: Final = 6
# Numbers below this come from the hex codes.
FIRST_LETTER_CODE: Final = 0x100


@dataclasses.dataclass(frozen=True)
class Group:
    """The models that one build of the program is for."""

    processor: str
    # Part of the names of the release's files: the models, for people to read.
    slug: str


CORTEX_A9: Final = Group("cortex-a9", "paperwhite-2-3-4-voyage-oasis-1-basic-1-2-3")
CORTEX_A7: Final = Group("cortex-a7", "oasis-2-3")
CORTEX_A53: Final = Group("cortex-a53", "paperwhite-5-6-7-basic-4-5-scribe-colorsoft")
GROUPS: Final = (CORTEX_A9, CORTEX_A7, CORTEX_A53)


@dataclasses.dataclass(frozen=True)
class Model:
    """A Kindle model."""

    name: str
    group: Group
    # The numbers its serial numbers stand for.
    ids: tuple[int, ...]
    tested: bool = False


def _ids(text: str) -> tuple[int, ...]:
    return tuple(int(word, 16) for word in text.split())


MODELS: Final = (
    Model(
        "Paperwhite 7 (2026)",
        CORTEX_A53,
        _ids("1720 1721 1722 1723 1724 1725 18B6 18B7 18B8"),
    ),
    Model(
        "Colorsoft 2 (2026)",
        CORTEX_A53,
        _ids("1726 1727 1728 1729 172A 172B 18B9 18BA 18BB"),
    ),
    Model("Paperwhite 6 (2024)", CORTEX_A53, _ids("C89 C86 C7F C7E E2A E25 E23 E28 E45 E5A")),
    Model("Paperwhite 5 (2021)", CORTEX_A53, _ids("690 700 6FF 7AD 829 82A 971 972 9B3")),
    Model(
        "Colorsoft (2024)",
        CORTEX_A53,
        _ids("E29 E24 E2B E26 E22 C9F E27 E5B E46 10A6 10A5 11D7"),
    ),
    Model("Basic 4 (2022)", CORTEX_A53, _ids("84D 8BB 86A 958 957 7F1 84C")),
    Model("Basic 5 (2024)", CORTEX_A53, _ids("E85 E86 E84 E83 2909 E82 E75")),
    Model("Scribe (2022)", CORTEX_A53, _ids("8F2 974 8C3 847 975 874 875 8E0")),
    Model("Scribe 2 (2024)", CORTEX_A53, _ids("FA0 FA1 FE5 F9D FE4 FE3 102E 102D")),
    Model("Scribe 3 (2025)", CORTEX_A53, _ids("12F0 12EE 12F4 11E8 11EA 10A4")),
    Model("Scribe Colorsoft (2025)", CORTEX_A53, _ids("13BF 12EF 12F1 11E9 11EB 10D7")),
    Model(
        "Paperwhite 4 (2018)",
        CORTEX_A9,
        _ids("2F7 361 362 363 364 365 366 367 372 373 374 375 376 402 403 4D8 4D9 4DA 4DB 4DC 4DD"),
        tested=True,
    ),
    Model("Basic 3 (2019)", CORTEX_A9, _ids("414 3CF 3D0 3D1 3D2 3AB")),
    Model("Oasis 3 (2019)", CORTEX_A7, _ids("434 3D8 3D7 3D6 3D5 3D4")),
    Model(
        "Oasis 2 (2017)",
        CORTEX_A7,
        _ids("295 296 297 298 2E1 2E2 2E6 2E7 2E8 341 342 343 344 347 34A"),
    ),
    Model("Oasis (2016)", CORTEX_A9, _ids("20C 20D 219 21A 21B 21C")),
    Model(
        "Paperwhite 3 (2015)",
        CORTEX_A9,
        _ids("201 202 204 205 206 207 26B 26C 26D 26E 26F 270 293 294"),
    ),
    Model("Basic 2 (2016)", CORTEX_A9, _ids("1BC 269 26A")),
    Model("Voyage (2014)", CORTEX_A9, _ids("13 54 2A 4F 52 53")),
    Model("Paperwhite 2 (2013)", CORTEX_A9, _ids("D4 5A D5 D6 D7 D8 F2 17 60 F4 F9 62 61 5F")),
    Model("Basic (2014)", CORTEX_A9, _ids("C6 DD")),
)

# Older Kindles that are known and refused.
TOO_OLD: Final = {
    "Kindle 1, 2, DX, Keyboard or 4": _ids("01 02 03 04 05 09 06 08 0A 0E 23"),
    "Kindle Touch": _ids("0F 10 11 12"),
    "first Paperwhite": _ids("24 1B 1C 1D 1F 20"),
}


def model_code(serial: str) -> str | None:
    """The characters of a serial number that name the model."""
    serial = serial.strip().upper()
    if len(serial) < SERIAL_LENGTH:
        return None
    return serial[2:4] if serial.startswith(HEX_SERIALS) else serial[3:6]


def number(code: str) -> int | None:
    """The number a model code stands for, None if it is no code."""
    base = 16 if len(code) == 2 else len(ALPHABET)
    value = 0
    for letter in code:
        digit = ALPHABET.find(letter)
        if not 0 <= digit < base:
            return None
        value = value * base + digit
    return value


def serial_code(model_id: int) -> str:
    """The model code a serial number has for this number."""
    if model_id < FIRST_LETTER_CODE:
        return f"{model_id:02X}"
    letters = ""
    for _ in range(3):
        model_id, digit = divmod(model_id, len(ALPHABET))
        letters = ALPHABET[digit] + letters
    return letters


def model_of(code: str | None) -> Model | None:
    """The model with this code."""
    value = None if code is None else number(code)
    return next((m for m in MODELS if value in m.ids), None)


def named(name: str) -> Model | None:
    """The model of exactly this name."""
    return next((m for m in MODELS if m.name == name), None)


def models_of(group: Group) -> list[Model]:
    """The models of a build."""
    return [m for m in MODELS if m.group == group]


def group_of(processor: str) -> Group | None:
    """The build for this processor."""
    return next((g for g in GROUPS if g.processor == processor), None)


def choices() -> str:
    """Every model, one on a line."""
    return "".join(f"\n  {m.name}" for m in MODELS)


class Support(enum.Enum):
    """How well a Kindle is supported, in the words shown."""

    TESTED = "Tested."
    EXPERIMENTAL = "Experimental. Nobody has tried Kashkol on this Kindle."
    UNKNOWN = "The model is not known. You must name it."
    NOT_SUPPORTED = "Not supported. Kashkol does not run on this Kindle."


@dataclasses.dataclass(frozen=True)
class Verdict:
    """What is known of a Kindle."""

    support: Support
    reason: str
    model: Model | None = None


def judge(code: str | None, firmware: str | None) -> Verdict:
    """The verdict for a model code and a firmware version."""
    value = None if code is None else number(code)
    for name, ids in TOO_OLD.items():
        if value in ids:
            reason = f"This is a {name}: it is older than the Paperwhite 2."
            return Verdict(Support.NOT_SUPPORTED, reason)
    model = model_of(code)
    if model is None:
        reason = "The model could not be read." if code is None else f"Model code {code}."
        return Verdict(Support.UNKNOWN, reason)
    if not model.tested:
        return Verdict(Support.EXPERIMENTAL, f"{model.name}.", model)
    if firmware and firmware.split(".")[:3] == TARGET_FIRMWARE.split("."):
        return Verdict(Support.TESTED, f"{model.name}, firmware {firmware}.", model)
    reason = f"{model.name}, firmware {firmware or 'unknown'}, not {TARGET_FIRMWARE}."
    return Verdict(Support.EXPERIMENTAL, reason, model)


def confirmed(verdict: Verdict, name: str | None, *, writes: bool) -> Model:
    """The model to install for. `name` is the model the person confirmed.

    A model that is not tested is written to only with its exact name, and one
    that could not be read is never guessed.
    """
    model = verdict.model
    if model is None:
        model = None if name is None else named(name)
        if model is None:
            raise Problem(
                f"{verdict.reason} Look in Settings, Device Options, Device Info. Then add "
                f"--model with one of these names:{choices()}\nNothing was changed."
            )
        return model
    if name is not None and name != model.name:
        raise Problem(f"You named {name}, but this Kindle is a {model.name}. Nothing was changed.")
    if writes and name is None and verdict.support != Support.TESTED:
        raise Problem(
            f"{verdict.support.value} {verdict.reason} "
            f'To install anyway, add --model "{model.name}". Nothing was changed.'
        )
    return model
