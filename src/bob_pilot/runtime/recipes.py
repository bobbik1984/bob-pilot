"""Zero-cost deterministic Recipe Recorder & Replayer for frequent web workflows."""

from __future__ import annotations

import json
import re
from dataclasses import asdict, dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from urllib.parse import quote, urlparse

from bob_pilot.executor.web_executor import WebExecutor
from bob_pilot.host.safety import extract_origin
from bob_pilot.security.audit import sanitize_text

_SAFE_RECIPE_NAME = re.compile(r"^[a-zA-Z0-9][a-zA-Z0-9_-]{0,60}$")
_PLACEHOLDER_RE = re.compile(r"\{\{([a-zA-Z0-9_]+)\}\}")
_FORBIDDEN_RECIPE_ACTIONS = frozenset({"credential_entry", "password_change", "payment_confirm"})


@dataclass(frozen=True)
class RecipeStep:
    action: str  # "goto" | "type_label" | "click_label" | "scroll"
    target_label: str = ""
    role_hint: str = ""
    text_template: str = ""
    url_template: str = ""
    dy: int = 500


@dataclass(frozen=True)
class Recipe:
    name: str
    origin: str
    description: str
    steps: list[RecipeStep] = field(default_factory=list)
    created_at: str = field(default_factory=lambda: datetime.now(timezone.utc).isoformat())
    version: int = 1

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> Recipe:
        steps = [
            RecipeStep(
                action=str(s["action"]),
                target_label=str(s.get("target_label", "")),
                role_hint=str(s.get("role_hint", "")),
                text_template=str(s.get("text_template", "")),
                url_template=str(s.get("url_template", "")),
                dy=int(s.get("dy", 500)),
            )
            for s in data.get("steps", [])
        ]
        return cls(
            name=str(data["name"]),
            origin=str(data.get("origin", "")),
            description=str(data.get("description", "")),
            steps=steps,
            created_at=str(data.get("created_at", "")),
            version=int(data.get("version", 1)),
        )


def _render_template(template: str, params: dict[str, str], *, url_encode: bool = False) -> str:
    def _replace(match: re.Match[str]) -> str:
        key = match.group(1)
        if key not in params:
            raise ValueError(f"Missing required recipe parameter: {key}")
        val = str(params[key])
        return quote(val, safe="") if url_encode else val

    return _PLACEHOLDER_RE.sub(_replace, template)


def _validate_recipe(recipe: Recipe) -> None:
    if recipe.description and sanitize_text(recipe.description) != recipe.description:
        raise ValueError("Refusing to persist secret-like text in recipe description")
    origin = extract_origin(recipe.origin) if recipe.origin else ""
    for step in recipe.steps:
        if step.action in _FORBIDDEN_RECIPE_ACTIONS:
            raise ValueError(f"Refusing to persist forbidden action in recipe: {step.action}")
        if "password" in step.target_label.lower() or "密码" in step.target_label:
            raise ValueError(f"Refusing to persist password-related step in recipe: {step.target_label}")
        if step.text_template and sanitize_text(step.text_template) != step.text_template:
            raise ValueError("Refusing to persist secret-like text in recipe template")
        if step.url_template:
            if sanitize_text(step.url_template) != step.url_template:
                raise ValueError("Refusing to persist secret-like text in recipe url_template")
            parsed = urlparse(step.url_template)
            if parsed.scheme and parsed.scheme.lower() not in {"http", "https"}:
                raise ValueError(f"Unsupported recipe URL scheme: {parsed.scheme}")
            if origin and parsed.netloc and extract_origin(step.url_template) != origin:
                raise ValueError("Recipe step URL origin does not match declared recipe.origin")


class RecipeStore:
    """UTF-8 JSON store refusing password/credential/secret steps."""

    def __init__(self, recipes_dir: Path) -> None:
        self.recipes_dir = Path(recipes_dir)

    def _validate_name(self, name: str) -> Path:
        if not _SAFE_RECIPE_NAME.match(name):
            raise ValueError(f"Invalid recipe name: {name!r}")
        return self.recipes_dir / f"{name}.json"

    def save(self, recipe: Recipe) -> Path:
        path = self._validate_name(recipe.name)
        _validate_recipe(recipe)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(recipe.to_dict(), ensure_ascii=False, indent=2), encoding="utf-8")
        return path

    def load(self, name: str) -> Recipe:
        path = self._validate_name(name)
        if not path.exists():
            raise FileNotFoundError(f"Recipe not found: {name}")
        data = json.loads(path.read_text(encoding="utf-8"))
        rec = Recipe.from_dict(data)
        _validate_recipe(rec)
        return rec

    def list_recipes(self) -> list[dict[str, Any]]:
        if not self.recipes_dir.exists():
            return []
        items: list[dict[str, Any]] = []
        for p in sorted(self.recipes_dir.glob("*.json")):
            try:
                rec = Recipe.from_dict(json.loads(p.read_text(encoding="utf-8")))
                items.append(
                    {
                        "name": rec.name,
                        "origin": rec.origin,
                        "description": rec.description,
                        "steps": len(rec.steps),
                        "version": rec.version,
                    }
                )
            except (OSError, ValueError, KeyError):
                continue
        return items


class RecipeReplayer:
    """Replays saved web recipes at $0 LLM cost through WebExecutor safety gates."""

    def __init__(self, web_executor: WebExecutor) -> None:
        self.web_executor = web_executor

    @staticmethod
    def _match_element_som_id(elements: list[dict[str, Any]], label_query: str, role_hint: str = "") -> int | None:
        q = label_query.strip().lower()
        if not q:
            return None
        r_hint = role_hint.strip().lower()
        candidates = [
            e
            for e in elements
            if (not r_hint or str(e.get("role", "")).lower() == r_hint or str(e.get("tag", "")).lower() == r_hint)
        ]
        exact = [e for e in candidates if str(e.get("label", "")).strip().lower() == q]
        if len(exact) == 1:
            return int(exact[0]["som_id"])
        if len(exact) > 1:
            return None  # Ambiguous exact match — fail closed.
        partial = [e for e in candidates if q in str(e.get("label", "")).strip().lower()]
        if len(partial) == 1:
            return int(partial[0]["som_id"])
        return None

    def replay(self, recipe: Recipe, params: dict[str, str] | None = None) -> dict[str, Any]:
        resolved_params = params or {}
        declared_origin = extract_origin(recipe.origin) if recipe.origin else ""
        step_results: list[dict[str, Any]] = []

        for idx, step in enumerate(recipe.steps, start=1):
            if step.action == "goto":
                try:
                    url = _render_template(step.url_template, resolved_params, url_encode=True)
                except ValueError as exc:
                    return {"ok": False, "stopped_at_step": idx, "status": "invalid_params", "message": str(exc), "results": step_results}
                parsed = urlparse(url)
                if parsed.scheme.lower() not in {"http", "https"}:
                    return {"ok": False, "stopped_at_step": idx, "status": "denied", "message": "Unsupported URL scheme", "results": step_results}
                if declared_origin and extract_origin(url) != declared_origin:
                    return {"ok": False, "stopped_at_step": idx, "status": "origin_mismatch", "message": "URL origin does not match recipe.origin", "results": step_results}
                res = self.web_executor.goto(url)
            elif step.action == "scroll":
                res = self.web_executor.scroll(step.dy)
            elif step.action in {"type_label", "click_label"}:
                snap_res = self.web_executor.snapshot()
                if not snap_res.ok:
                    step_results.append({"step": idx, "action": step.action, "ok": False, "status": snap_res.status})
                    return {"ok": False, "stopped_at_step": idx, "status": snap_res.status, "results": step_results}
                live_url = str(snap_res.data.get("snapshot", {}).get("url", ""))
                if declared_origin and extract_origin(live_url) != declared_origin:
                    return {
                        "ok": False,
                        "stopped_at_step": idx,
                        "status": "origin_mismatch",
                        "message": "Live page origin drifted from recipe.origin",
                        "results": step_results,
                    }
                elements = snap_res.data.get("snapshot", {}).get("elements", [])
                som_id = self._match_element_som_id(elements, step.target_label, step.role_hint)
                if som_id is None:
                    step_results.append(
                        {"step": idx, "action": step.action, "ok": False, "status": "element_not_found_or_ambiguous"}
                    )
                    return {
                        "ok": False,
                        "stopped_at_step": idx,
                        "status": "element_not_found_or_ambiguous",
                        "target_label": step.target_label,
                        "results": step_results,
                    }
                if step.action == "type_label":
                    try:
                        text = _render_template(step.text_template, resolved_params, url_encode=False)
                    except ValueError as exc:
                        return {"ok": False, "stopped_at_step": idx, "status": "invalid_params", "message": str(exc), "results": step_results}
                    res = self.web_executor.type_som(som_id, text)
                else:
                    res = self.web_executor.click_som(som_id)
            else:
                step_results.append({"step": idx, "action": step.action, "ok": False, "status": "unsupported_step"})
                return {"ok": False, "stopped_at_step": idx, "status": "unsupported_step", "results": step_results}

            step_results.append({"step": idx, "action": step.action, "ok": res.ok, "status": res.status})
            if not res.ok:
                return {
                    "ok": False,
                    "stopped_at_step": idx,
                    "status": res.status,
                    "message": res.message,
                    "results": step_results,
                }

        return {"ok": True, "completed_steps": len(step_results), "results": step_results, "llm_cost_usd": 0.0}
