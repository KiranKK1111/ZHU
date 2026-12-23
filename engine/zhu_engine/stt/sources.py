"""Finding a speech model's files on Hugging Face: the right repository, the right version, and
each file by what it is, so that a renamed repository, a rewritten history or renamed files do
not stop a download.

How a model is found (``resolve``):

1. **Where.** The repositories the catalog names (``ModelSpec.repos``, the first one first), then
   repositories found by searching Hugging Face, from the publishers the catalog trusts for that
   model only (``ModelSpec.publishers``). A search turns up many copies of a popular model
   (quantized for other runtimes, fine-tuned for another language, re-uploaded by anyone); only
   a trusted publisher's repository is ever downloaded from. Hugging Face follows a renamed
   repository by itself; the name it answers with is the one used.
2. **Which version.** The repository's history, newest first. A version qualifies when it holds a
   file for every role the back end needs (``ROLES``): files are recognised by patterns, not by
   exact names. Versions are told apart by what their files hold (their SHA-256, which Hugging
   Face lists), not by commit id: a publisher who rewrites the history gives the same files new
   commit ids, and they are still recognised.
3. **Which one first.** A version whose files ZHU has checked (``VERIFIED``, and what this
   computer found out itself, ``Learned``) comes before one nobody has tried; a version known
   not to work never comes. Among equals the newest comes first. So a new export is taken up by
   itself, while one that worked is kept until it is gone.

After the download every file is checked against the SHA-256 Hugging Face listed, and the model
is run once (``verify`` in models.py). A version that fails is remembered as such on this
computer and the next one is tried.

What was installed is written next to the files (``Manifest``): the repository, the version, and
which file is which. The back end loads the files the manifest names.
"""

from __future__ import annotations

import hashlib
import json
import logging
import re
import time
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Iterable, Optional

log = logging.getLogger(__name__)

MANIFEST = ".zhu-model.json"
LEARNED = ".zhu-sources.json"  # in the models folder: what this computer found out about versions
MAX_VERSIONS = 15  # how far back a repository's history is looked at


@dataclass(frozen=True)
class Role:
    """A file a back end needs, recognised by its name (patterns tried in order, on the file's
    own name, case ignored). ``scope``: ``cpu`` for what every installation needs, ``gpu`` for
    what only the graphics card uses."""

    name: str
    patterns: tuple[str, ...]
    scope: str = "cpu"
    required: bool = True

    def matches(self, filename: str) -> bool:
        base = filename.rsplit("/", 1)[-1]
        return any(re.search(p, base, re.IGNORECASE) for p in self.patterns)


ROLES: dict[str, tuple[Role, ...]] = {
    "parakeet": (
        Role("preprocessor", (r"^nemo\d+\.onnx$", r"^preprocessor.*\.onnx$")),
        Role("encoder_cpu", (r"^encoder[-_.]?model\.int8\.onnx$", r"^encoder.*[-_.]int8\.onnx$")),
        Role("decoder_cpu", (r"^decoder[-_.]?joint[-_.]?model\.int8\.onnx$", r"^decoder.*[-_.]int8\.onnx$")),
        Role("vocab", (r"^vocab\.txt$", r"^tokens\.txt$")),
        Role("config", (r"^config\.json$",), required=False),
        # FP32 (not FP16, not INT8): what DirectML runs.
        Role("encoder_gpu", (r"^encoder[-_.]?model\.onnx$", r"^encoder(?!.*(int8|fp16|q4|q8|uint8)).*\.onnx$"), "gpu"),
        Role("decoder_gpu", (r"^decoder[-_.]?joint[-_.]?model\.onnx$", r"^decoder(?!.*(int8|fp16|q4|q8|uint8)).*\.onnx$"), "gpu"),
    ),
    "whisper": (
        Role("model", (r"^model\.bin$",)),
        Role("config", (r"^config\.json$",)),
        Role("tokenizer", (r"^tokenizer\.json$",)),
        Role("vocabulary", (r"^vocabulary\.(json|txt)$",), required=False),
        Role("preprocessor", (r"^preprocessor_config\.json$",), required=False),
    ),
}

# Exports whose files ZHU has checked, told by the SHA-256 of their files (any repository, any
# commit id). ``gpu``: they also run on the graphics card (True), do not (False), or that was not
# tried (None). Checked on the development laptop (RTX 5060, onnxruntime-directml 1.24.4).
VERIFIED: dict[str, tuple[dict, ...]] = {
    "parakeet-tdt-0.6b-v3": (
        # Benchmarked 2026-11-17 (docs/BENCHMARKS.md); published as 676e7dfc after the rewrite.
        {"files": {"encoder_cpu": "6139d2fa7e1b086097b277c7149725edbab89cc7c7ae64b23c741be4055aff09",
                   "decoder_cpu": "eea7483ee3d1a30375daedc8ed83e3960c91b098812127a0d99d1c8977667a70"}, "cpu": True, "gpu": True},
        # The export of 2026-12-20 (2b137ccb): right on the processor; its FP32 encoder fails
        # under DirectML in a Reshape node, whatever the input.
        {"files": {"encoder_cpu": "e8d4ad9e39f32d3fa75d7b688bd125fb9e4e471f84ef633254d8407982c80642",
                   "decoder_cpu": "d72f8bc415771d70a03ce0bc5cb4d585ea1affb38d6c8177b44552915e5863b6"}, "cpu": True, "gpu": False},
    ),
    "parakeet-tdt-0.6b-v2": (
        {"files": {"encoder_cpu": "3e0581fda6ab843888b51e56d7ee78b6d5bc3237ec113af1f732d1d5286aa155",
                   "decoder_cpu": "a449f49acd68979d418651dd2dcb737cc0f1bf0225e009e29ee326354edbf7d3"}, "cpu": True, "gpu": True},
        {"files": {"encoder_cpu": "cae99be49f7c3534ca5325aa268a824cea7892041683d52e2827d6797b1da93f",
                   "decoder_cpu": "6f7419a468f5d001f29d80ff0fbaf11974232e92de5de69e98ac3b1598a527f4"}, "cpu": True, "gpu": False},
    ),
}


@dataclass(frozen=True)
class RemoteFile:
    path: str  # in the repository
    size: Optional[int]
    sha256: Optional[str]  # large files only (Hugging Face lists it for files kept in LFS)


@dataclass
class Version:
    """One version of a repository that holds a file for every required role."""

    repo: str
    revision: str
    created: str
    files: dict[str, RemoteFile]  # role -> file
    extra: dict[str, list[RemoteFile]] = field(default_factory=dict)  # role -> files that go with it (external weights)

    def fingerprint(self) -> dict[str, str]:
        return {r: f.sha256 for r, f in self.files.items() if f.sha256}

    def files_for(self, scope: str, roles: Iterable[Role]) -> list[tuple[str, RemoteFile]]:
        """The files of the roles of a scope, with what goes with them."""
        out: list[tuple[str, RemoteFile]] = []
        for role in roles:
            if role.scope == scope and role.name in self.files:
                out.append((role.name, self.files[role.name]))
                out.extend((role.name, f) for f in self.extra.get(role.name, ()))
        return out

    def size(self, scope: str, roles: Iterable[Role]) -> int:
        return sum(f.size or 0 for _, f in self.files_for(scope, roles))


def match_files(paths: dict[str, RemoteFile], roles: Iterable[Role]) -> tuple[dict[str, RemoteFile], dict[str, list[RemoteFile]]]:
    """Which file of a repository is which role. The first pattern that a file matches wins, and
    a file is used for one role only. A file whose name begins with a chosen file's name (an
    ONNX model's external weights: ``encoder-model.onnx.data``) goes with it."""
    chosen: dict[str, RemoteFile] = {}
    taken: set[str] = set()
    names = sorted(paths)
    for role in roles:
        for pattern in role.patterns:
            hit = next((n for n in names if n not in taken and re.search(pattern, n.rsplit("/", 1)[-1], re.IGNORECASE)), None)
            if hit:
                chosen[role.name] = paths[hit]
                taken.add(hit)
                break
    extra: dict[str, list[RemoteFile]] = {}
    for role_name, f in chosen.items():
        companions = [paths[n] for n in names if n != f.path and n not in taken and n.startswith(f.path) and n[len(f.path):] in (".data", "_data", ".weights")]
        if companions:
            extra[role_name] = companions
            taken.update(c.path for c in companions)
    return chosen, extra


class Learned:
    """What this computer found out about versions (``models/.zhu-sources.json``): which did not
    run, so that they are not downloaded again. Keyed by fingerprint, like ``VERIFIED``."""

    def __init__(self, root: Path) -> None:
        self.path = root / LEARNED
        try:
            self.data: dict = json.loads(self.path.read_text("utf-8")) if self.path.exists() else {}
        except (OSError, ValueError):
            self.data = {}

    @staticmethod
    def _key(fingerprint: dict[str, str]) -> str:
        return hashlib.sha256(json.dumps(sorted(fingerprint.items())).encode()).hexdigest()[:24]

    def get(self, fingerprint: dict[str, str]) -> dict:
        return self.data.get(self._key(fingerprint), {}) if fingerprint else {}

    def note(self, fingerprint: dict[str, str], scope: str, works: bool, why: str = "") -> None:
        if not fingerprint:
            return
        entry = self.data.setdefault(self._key(fingerprint), {})
        entry[scope] = works
        if why:
            entry[f"{scope}_why"] = why[:300]
        entry["at"] = time.strftime("%Y-%m-%d %H:%M")
        try:
            self.path.parent.mkdir(parents=True, exist_ok=True)
            self.path.write_text(json.dumps(self.data, indent=1), encoding="utf-8")
        except OSError:
            log.warning("could not write %s", self.path)


def known(model: str, fingerprint: dict[str, str], learned: Optional[Learned]) -> dict:
    """What is known about an export: ``{"cpu": bool|None, "gpu": bool|None}``. This computer's own
    findings come before the catalog's."""
    out: dict = {"cpu": None, "gpu": None}
    for entry in VERIFIED.get(model, ()):
        if fingerprint and all(fingerprint.get(r) == sha for r, sha in entry["files"].items()):
            out.update({k: entry.get(k) for k in ("cpu", "gpu")})
    if learned is not None:
        out.update({k: v for k, v in learned.get(fingerprint).items() if k in ("cpu", "gpu")})
    return out


def rank(model: str, versions: list[Version], learned: Optional[Learned], want_gpu: bool) -> list[Version]:
    """The versions in the order they are tried: none known not to work on the processor; checked
    ones first (also checked on the graphics card first, where it is wanted); then the newest."""
    def score(v: Version) -> tuple:
        k = known(model, v.fingerprint(), learned)
        return (k["cpu"] is True, want_gpu and k["gpu"] is True, want_gpu and k["gpu"] is not False, v.created)

    usable = [v for v in versions if known(model, v.fingerprint(), learned)["cpu"] is not False]
    return sorted(usable, key=score, reverse=True)


def versions_of(api, repo: str, roles: tuple[Role, ...], limit: int = MAX_VERSIONS) -> list[Version]:
    """The versions of a repository that hold every required role, newest first. ``repo`` may be a
    former name: the name Hugging Face answers with is used."""
    info = api.model_info(repo)
    repo = getattr(info, "id", None) or repo
    try:
        commits = api.list_repo_commits(repo)[:limit]
    except Exception:  # the history cannot be listed: the current version alone
        commits = [type("C", (), {"commit_id": getattr(info, "sha", None), "created_at": getattr(info, "last_modified", "")})()]
    out: list[Version] = []
    seen: set[str] = set()
    for c in commits:
        if not c.commit_id:
            continue
        info = api.model_info(repo, revision=c.commit_id, files_metadata=True)
        paths = {s.rfilename: RemoteFile(s.rfilename, s.size, (s.lfs.sha256 if getattr(s, "lfs", None) else None)) for s in (info.siblings or [])}
        chosen, extra = match_files(paths, roles)
        if not all(r.name in chosen for r in roles if r.required and r.scope == "cpu"):
            continue
        v = Version(repo, c.commit_id, str(c.created_at), chosen, extra)
        key = json.dumps(sorted(v.fingerprint().items())) or c.commit_id
        if key in seen:  # the same files as a newer version: only that one is kept
            continue
        seen.add(key)
        out.append(v)
    return out


def candidates(api, spec, roles: tuple[Role, ...], search_limit: int = 20) -> list[Version]:
    """Every qualifying version the catalog's repositories and its trusted publishers' repositories
    hold, newest first within each repository."""
    repos: list[str] = list(spec.repos)
    if spec.search:
        for publisher in spec.publishers:
            try:
                for m in api.list_models(search=spec.search, author=publisher, limit=search_limit):
                    if m.id not in repos and spec.accepts(m.id):
                        repos.append(m.id)
            except Exception as exc:
                log.info("searching %s on Hugging Face failed: %s", publisher, exc)
    out: list[Version] = []
    names: set[str] = set()
    for repo in repos:
        try:
            found = versions_of(api, repo, roles)
        except Exception as exc:  # gone, private, or not reachable: the next one
            log.info("%s: %s", repo, str(exc).splitlines()[0][:200])
            continue
        if found and found[0].repo in names:
            continue
        names.update(v.repo for v in found[:1])
        out.extend(found)
    return out


@dataclass
class Manifest:
    """What is installed in a model's folder, written last (an installation without it is not
    finished). ``files``: role -> file name in the folder. ``gpu``: the graphics card's files are
    there and ran (True), were not taken or did not run (False)."""

    model: str
    repo: str
    revision: str
    files: dict[str, str]
    sha256: dict[str, str]
    gpu: bool = False
    installed_at: str = ""

    def save(self, folder: Path) -> None:
        self.installed_at = self.installed_at or time.strftime("%Y-%m-%d %H:%M")
        (folder / MANIFEST).write_text(json.dumps(asdict(self), indent=1), encoding="utf-8")

    @staticmethod
    def load(folder: Path) -> Optional["Manifest"]:
        p = folder / MANIFEST
        try:
            data = json.loads(p.read_text("utf-8"))
            return Manifest(**{k: v for k, v in data.items() if k in Manifest.__dataclass_fields__})
        except (OSError, ValueError, TypeError):
            return None


def sha256_of(path: Path, chunk: int = 8 << 20) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while block := f.read(chunk):
            h.update(block)
    return h.hexdigest()
