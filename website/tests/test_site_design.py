"""Enforce zero-slop rules and WCAG 2.1 AA contrast for manabot.gg."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
import re

SITE_DIR = Path(__file__).resolve().parent.parent
SITE_CSS = SITE_DIR / "static" / "site.css"
SITE_HTML = SITE_DIR / "index.html"

_COLOUR_LITERAL = re.compile(
    r"#[0-9a-fA-F]{3,8}\b"
    r"|\b(?:rgba?|hsla?|oklch|lab|lch)\("
    r"|\b(?:white|black|red|green|blue|gray|grey|ivory|gold)\b",
    re.IGNORECASE,
)
_PX = re.compile(r"^(\d+(?:\.\d+)?)px$")
_BORDER_WIDTH = re.compile(r"(?:^|\s)(\d+(?:\.\d+)?)px\b")


@dataclass(frozen=True)
class Declaration:
    property: str
    value: str
    line: int
    selectors: tuple[str, ...]


def _declarations(css: str) -> list[Declaration]:
    cleaned = re.sub(
        r"/\*.*?\*/",
        lambda m: re.sub(r"[^\n]", " ", m.group(0)),
        css,
        flags=re.DOTALL,
    )
    found: list[Declaration] = []
    contexts: list[str] = []
    start = 0
    for i, ch in enumerate(cleaned):
        if ch == "{":
            contexts.append(cleaned[start:i].strip())
            start = i + 1
        elif ch in (";", "}"):
            chunk = cleaned[start:i]
            colon = chunk.find(":")
            if colon > 0 and not chunk.lstrip().startswith("@"):
                prop = chunk[:colon].strip()
                if re.fullmatch(r"-?-?[a-zA-Z0-9-]+", prop):
                    offset = len(chunk) - len(chunk.lstrip())
                    line = cleaned.count("\n", 0, start + offset) + 1
                    found.append(
                        Declaration(
                            property=prop,
                            value=chunk[colon + 1 :].strip(),
                            line=line,
                            selectors=tuple(contexts),
                        )
                    )
            if ch == "}" and contexts:
                contexts.pop()
            start = i + 1
    return found


def _hex_to_rgb(hex_color: str) -> tuple[float, float, float]:
    h = hex_color.lstrip("#")
    assert len(h) == 6, f"expected 6-digit hex color, got {hex_color!r}"
    return (int(h[0:2], 16) / 255.0, int(h[2:4], 16) / 255.0, int(h[4:6], 16) / 255.0)


def _luminance(hex_color: str) -> float:
    def channel(c: float) -> float:
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    r, g, b = _hex_to_rgb(hex_color)
    return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)


def _contrast(fg: str, bg: str) -> float:
    l1, l2 = _luminance(fg), _luminance(bg)
    hi, lo = max(l1, l2), min(l1, l2)
    return (hi + 0.05) / (lo + 0.05)


def test_site_css_obeys_zero_slop_rules() -> None:
    css = SITE_CSS.read_text(encoding="utf-8")
    findings: list[str] = []

    for decl in _declarations(css):
        in_font_face = any(s.startswith("@font-face") for s in decl.selectors)
        in_print = any(s.startswith("@media print") for s in decl.selectors)
        is_var_def = decl.property.startswith("--")

        if "!important" in decl.value and not in_print:
            findings.append(f"line {decl.line}: !important is forbidden ({decl.property})")
        if in_font_face or is_var_def:
            continue

        if decl.property in ("backdrop-filter", "-webkit-backdrop-filter"):
            findings.append(f"line {decl.line}: glassmorphism ({decl.property}) is banned")
        if decl.property == "text-transform" and decl.value != "none":
            findings.append(f"line {decl.line}: text-transform {decl.value!r} is banned")
        if decl.property == "text-align" and decl.value == "justify":
            findings.append(f"line {decl.line}: justified text is banned")
        if "radial-gradient(" in decl.value:
            findings.append(f"line {decl.line}: radial-gradient ambient halo is banned")
        if decl.property.startswith("animation") and "infinite" in decl.value:
            findings.append(f"line {decl.line}: perpetual infinite animation is banned")
        if decl.property in ("border-left", "border-inline-start"):
            width = _BORDER_WIDTH.search(decl.value)
            if width and float(width.group(1)) >= 2.0:
                findings.append(
                    f"line {decl.line}: side-tab accent stripe ({decl.property}: {decl.value})"
                )
        if _COLOUR_LITERAL.search(decl.value):
            findings.append(
                f"line {decl.line}: raw colour literal outside :root ({decl.property}: {decl.value})"
            )
        if decl.property == "font-size":
            px = _PX.fullmatch(decl.value)
            if px and float(px.group(1)) < 12.0:
                findings.append(f"line {decl.line}: sub-12px font-size ({decl.value})")

    assert not findings, "Design violations in site.css:\n" + "\n".join(findings)


def test_palette_meets_wcag_aa_contrast() -> None:
    css = SITE_CSS.read_text(encoding="utf-8")
    tokens: dict[str, str] = {}

    for decl in _declarations(css):
        if not decl.property.startswith("--"):
            continue
        for sel in decl.selectors:
            if ":root" in sel:
                tokens[decl.property] = decl.value

    pairs = [
        ("--velvet-ink", "--velvet"),
        ("--velvet-muted", "--velvet"),
        ("--velvet-ink", "--velvet-active"),
        ("--velvet", "--mark"),
        ("--mark", "--velvet"),
        ("--mark", "--velvet-deep"),
        ("--velvet-ink", "--velvet-deep"),
        ("--ink", "--page"),
        ("--ink", "--surface"),
        ("--ink", "--surface-tint"),
        ("--ink", "--surface-muted"),
        ("--ink-2", "--page"),
        ("--ink-2", "--surface"),
        ("--ink-3", "--page"),
        ("--ink-3", "--surface"),
        ("--accent-ink", "--page"),
        ("--accent-ink", "--surface"),
        ("--on-accent", "--accent"),
    ]

    failures: list[str] = []
    for fg_key, bg_key in pairs:
        ratio = _contrast(tokens[fg_key], tokens[bg_key])
        if ratio < 4.5:
            failures.append(
                f"{fg_key} ({tokens[fg_key]}) on {bg_key} ({tokens[bg_key]}): "
                f"{ratio:.2f}:1 < 4.5:1"
            )

    assert not failures, "WCAG AA contrast failures:\n" + "\n".join(failures)


def test_homepage_avoids_theme_toggle_and_slop_tells() -> None:
    html = SITE_HTML.read_text(encoding="utf-8")
    assert "data-theme-pick" not in html
    assert "Evening" not in html
    assert "↗" not in html
    assert "→" not in html
