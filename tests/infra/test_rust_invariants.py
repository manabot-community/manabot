"""Fast static checks enforcing Rust engine invariants without recompiling."""

from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[2]


def test_no_card_specific_literals_in_engine_flow() -> None:
    """Engine flow stays generic; card-specific logic belongs in card definitions."""
    card_key = re.compile(r'==\s*"[a-z0-9]{3}\.[a-z0-9_]+"')
    card_name = re.compile(r'\.(?:name|key)\s*==\s*"[^"]+"')
    violations: list[str] = []
    for path in sorted((ROOT / "managym/src/flow").rglob("*.rs")):
        rel = path.relative_to(ROOT)
        if (
            "tests" in rel.parts
            or path.name == "tests.rs"
            or path.name.endswith("_tests.rs")
        ):
            continue
        code = path.read_text().split("#[cfg(test)]")[0]
        for lineno, line in enumerate(code.splitlines(), start=1):
            if card_key.search(line) or card_name.search(line):
                violations.append(f"{rel}:{lineno}: {line.strip()}")
    assert violations == []


def test_flow_and_agent_index_effective_activated_abilities() -> None:
    """Activation, payment, and offer code reads effective characteristics, not printed."""
    pattern = re.compile(r"\.printed\.activated_abilities|card\.activated_abilities")
    roots = [
        *sorted((ROOT / "managym/src/flow").rglob("*.rs")),
        *sorted((ROOT / "managym/src/agent").glob("action*.rs")),
        *sorted((ROOT / "managym/src/agent").glob("decision*.rs")),
        *sorted((ROOT / "managym/src/agent").glob("observation*.rs")),
    ]
    violations: list[str] = []
    for path in roots:
        code = path.read_text().split("#[cfg(test)]")[0]
        for lineno, line in enumerate(code.splitlines(), start=1):
            if pattern.search(line):
                violations.append(f"{path.relative_to(ROOT)}:{lineno}: {line.strip()}")
    assert violations == []


def test_policy_input_token_writers_use_unchecked_serializers() -> None:
    """Policy input writers use unchecked serializers so unreadable slots stay recoverable."""
    checked = re.compile(r"\b(?:into_rules_tokens|definition_tokens|rules_tokens)\s*\(")
    violations: list[str] = []
    for path in sorted((ROOT / "managym/src/policy_input").rglob("*.rs")):
        if path.name == "tests.rs":
            continue
        code = path.read_text().split("#[cfg(test)]")[0]
        for lineno, line in enumerate(code.splitlines(), start=1):
            if checked.search(line):
                violations.append(f"{path.relative_to(ROOT)}:{lineno}: {line.strip()}")
    assert violations == []


def test_decision_memory_labels_use_owner_prefix() -> None:
    """Decision-memory vocabulary labels keep an explicit DecisionMemory:: owner prefix."""
    text = (ROOT / "managym/src/agent/decision_memory.rs").read_text()
    assert 'format!("DecisionMemory::{name}")' in text


def test_runtime_env_and_python_use_fallible_projections() -> None:
    """Runtime env and Python boundary code uses fallible try_* projections, not panicking wrappers."""
    panicking = re.compile(
        r"\b(?:Observation::(?:new|for_player(?:_with_events)?)"
        r"|search_state::witness|build_continuation_frames)\s*\("
    )
    roots = [
        ROOT / "managym/src/agent/env.rs",
        ROOT / "managym/src/agent/rollout_pool.rs",
        ROOT / "managym/src/decision_context.rs",
        *sorted((ROOT / "managym/src/python").rglob("*.rs")),
    ]
    violations: list[str] = []
    for path in roots:
        code = path.read_text().split("#[cfg(test)]")[0]
        for lineno, line in enumerate(code.splitlines(), start=1):
            stripped = line.strip()
            if stripped.startswith("//"):
                continue
            if panicking.search(line):
                violations.append(f"{path.relative_to(ROOT)}:{lineno}: {stripped}")
    assert violations == []


_HEAP_WRAPPER = re.compile(r"\b(?:Box|Vec|Arc|Rc)\s*<")
_THREAD_LOCAL = re.compile(r"\b(?:std::)?thread_local!\s*\{")
_TYPE_ALIAS_HEAD = re.compile(r"\btype\s+([A-Za-z_]\w*)\s*=\s*")
_CFG_TEST_ITEM = re.compile(
    r"#\[cfg\(test\)\](?:\s*#\[[^\]]*\])*\s*"
    r"(?:pub(?:\([^)]*\))?\s+)?"
    r"(?:mod\s+\w+|(?:std::)?thread_local!|fn\s+\w+|impl\b|struct\s+\w+|enum\s+\w+|type\s+\w+|const\s+\w+|static\s+\w+)"
)


def _strip_rust_comments(source: str) -> str:
    return re.sub(r"//[^\n]*|/\*.*?\*/", "", source, flags=re.S)


def _find_matching(text: str, start: int, opener: str, closer: str) -> int:
    depth = 0
    for index in range(start, len(text)):
        char = text[index]
        if char == closer and closer == ">" and index > 0 and text[index - 1] in "-=":
            continue
        if char == opener:
            depth += 1
        elif char == closer:
            depth -= 1
            if depth == 0:
                return index
    return len(text) - 1


def _find_top_level(text: str, start: int, stop: str) -> int:
    depth = 0
    for index in range(start, len(text)):
        char = text[index]
        if char == ">" and index > 0 and text[index - 1] in "-=":
            continue
        if char in "([<{":
            depth += 1
        elif char in ")]>}":
            depth -= 1
        elif char == stop and depth == 0:
            return index
    return len(text)


def _strip_cfg_test_items(source: str) -> str:
    out: list[str] = []
    cursor = 0
    while match := _CFG_TEST_ITEM.search(source, cursor):
        out.append(source[cursor : match.start()])
        brace = source.find("{", match.end())
        semi = source.find(";", match.end())
        if brace != -1 and (semi == -1 or brace < semi):
            cursor = _find_matching(source, brace, "{", "}") + 1
        elif semi != -1:
            cursor = semi + 1
        else:
            cursor = match.end()
    out.append(source[cursor:])
    return "".join(out)


def _strip_heap_wrappers(type_expr: str) -> str:
    result = type_expr
    while match := _HEAP_WRAPPER.search(result):
        open_angle = match.end() - 1
        close_angle = _find_matching(result, open_angle, "<", ">")
        result = result[: match.start()] + "HeapPtr" + result[close_angle + 1 :]
    return result


def _has_inline_array(type_expr: str) -> bool:
    for index, char in enumerate(type_expr):
        if char != "[":
            continue
        end = _find_matching(type_expr, index, "[", "]")
        if _find_top_level(type_expr, index + 1, ";") < end:
            return True
    return False


def _thread_local_inline_arrays(source: str) -> list[str]:
    code = _strip_cfg_test_items(_strip_rust_comments(source))
    aliases: dict[str, str] = {}
    for match in _TYPE_ALIAS_HEAD.finditer(code):
        end = _find_top_level(code, match.end(), ";")
        aliases[match.group(1)] = code[match.end() : end].strip()
    violations: list[str] = []
    for match in _THREAD_LOCAL.finditer(code):
        open_brace = match.end() - 1
        close_brace = _find_matching(code, open_brace, "{", "}")
        body = code[open_brace + 1 : close_brace]
        for decl in re.finditer(r"\bstatic\s+([A-Za-z_]\w*)\s*:\s*", body):
            name = decl.group(1)
            type_end = _find_top_level(body, decl.end(), "=")
            type_expr = body[decl.end() : type_end].strip()
            expanded = type_expr
            for _ in range(8):
                next_expr = re.sub(
                    r"\b([A-Za-z_]\w*)\b",
                    lambda m: aliases.get(m.group(1), m.group(1)),
                    expanded,
                )
                if next_expr == expanded:
                    break
                expanded = next_expr
            if _has_inline_array(_strip_heap_wrappers(expanded)):
                violations.append(f"static {name}: {type_expr}")
    return violations


def test_thread_locals_keep_fixed_arrays_off_static_tls() -> None:
    """Non-test thread_local! statics box fixed arrays so Linux glibc can dlopen _managym."""
    roots = [
        *sorted((ROOT / "managym/src").rglob("*.rs")),
        *sorted((ROOT / "managym/state/src").rglob("*.rs")),
        *sorted((ROOT / "managym/cards/src").rglob("*.rs")),
    ]
    violations: list[str] = []
    for path in roots:
        rel = path.relative_to(ROOT)
        if (
            "tests" in rel.parts
            or path.name == "tests.rs"
            or path.name.endswith("_tests.rs")
        ):
            continue
        for hit in _thread_local_inline_arrays(path.read_text()):
            violations.append(f"{rel}: {hit}")
    assert violations == [], (
        "Box fixed-size arrays in non-test thread_local! statics so Linux dlopen "
        "stays within static TLS:\n" + "\n".join(violations)
    )


def test_thread_local_array_detection_controls() -> None:
    direct = """
    thread_local! {
        static VALUES: [Cell<Option<i32>>; 512] = const { [const { Cell::new(None) }; 512] };
    }
    """
    aliased = """
    type Table = RefCell<[u64; 256]>;
    thread_local! {
        static CACHE: Table = RefCell::new([0; 256]);
    }
    """
    boxed = """
    type Cache = Box<[Cell<Option<i32>>; 512]>;
    thread_local! {
        static VALUES: Cache = Box::new([const { Cell::new(None) }; 512]);
    }
    """
    test_only = """
    #[cfg(test)]
    thread_local! {
        static SCRATCH: [u8; 1024] = const { [0; 1024] };
    }
    """
    assert _thread_local_inline_arrays(direct) == [
        "static VALUES: [Cell<Option<i32>>; 512]"
    ]
    assert _thread_local_inline_arrays(aliased) == ["static CACHE: Table"]
    assert _thread_local_inline_arrays(boxed) == []
    assert _thread_local_inline_arrays(test_only) == []
