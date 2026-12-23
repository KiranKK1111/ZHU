"""Finding a speech model's files (stt/sources.py) and installing them (stt/models.py ModelDownloader),
against a stand-in for Hugging Face: renamed repositories, rewritten histories, renamed files,
copies by strangers, files that are not what they claim, and versions that do not run."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
from types import SimpleNamespace

import pytest

from zhu_engine.stt import parakeet, sources
from zhu_engine.stt.models import CATALOG, ModelDownloader, Unusable, gpu_ready, installed_version, is_installed

V3 = "parakeet-tdt-0.6b-v3"
ROLES = sources.ROLES["parakeet"]


def blob(text: str) -> bytes:
    return text.encode() * 10


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def export(tag: str, names: dict | None = None) -> dict[str, bytes]:
    """The files of one Parakeet export, as the publisher names them (``names`` renames some)."""
    files = {"nemo128.onnx": blob(f"pre"), "encoder-model.int8.onnx": blob(f"enc8 {tag}"), "decoder_joint-model.int8.onnx": blob(f"dec8 {tag}"),
             "encoder-model.onnx": blob(f"enc32 {tag}"), "encoder-model.onnx.data": blob(f"w32 {tag}"), "decoder_joint-model.onnx": blob(f"dec32 {tag}"),
             "encoder-model.fp16.onnx": blob(f"enc16 {tag}"), "vocab.txt": b"<blk> 0\n", "config.json": b"{}", "README.md": b"#", ".gitattributes": b""}
    for old, new in (names or {}).items():
        files[new] = files.pop(old)
    return files


class Hub:
    """Hugging Face as far as ZHU asks it: repositories with commits (newest first), a search,
    renamed repositories that answer under their new name."""

    def __init__(self) -> None:
        self.repos: dict[str, list[tuple[str, str, dict[str, bytes]]]] = {}  # repo -> [(commit, date, files)]
        self.renamed: dict[str, str] = {}
        self.fetched: list[tuple[str, str, str]] = []

    def add(self, repo: str, commit: str, date: str, files: dict[str, bytes]) -> None:
        self.repos.setdefault(repo, []).insert(0, (commit, date, files))

    def _repo(self, repo: str) -> str:
        repo = self.renamed.get(repo, repo)
        if repo not in self.repos:
            raise FileNotFoundError(f"404 {repo}")
        return repo

    def model_info(self, repo, revision=None, files_metadata=False):
        repo = self._repo(repo)
        commits = self.repos[repo]
        commit, _, files = commits[0] if revision is None else next(c for c in commits if c[0] == revision)
        siblings = [SimpleNamespace(rfilename=n, size=len(b), lfs=SimpleNamespace(sha256=sha(b)) if n.endswith((".onnx", ".data", ".bin")) else None)
                    for n, b in files.items()]
        return SimpleNamespace(id=repo, sha=commit, siblings=siblings)

    def list_repo_commits(self, repo):
        return [SimpleNamespace(commit_id=c, created_at=d) for c, d, _ in self.repos[self._repo(repo)]]

    def list_models(self, search, author=None, limit=20):
        return [SimpleNamespace(id=r) for r in self.repos if search in r and (author is None or r.startswith(author + "/"))]

    def fetch(self, repo, filename, local_dir, revision):
        files = next(c for c in self.repos[self._repo(repo)] if c[0] == revision)[2]
        dest = Path(local_dir) / filename
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(files[filename])
        self.fetched.append((repo, revision, filename))
        return str(dest)


# ------------------------------------------------------------------ which file is which
def test_files_are_recognised_by_what_they_are_not_by_exact_names():
    files = {n: sources.RemoteFile(n, len(b), sha(b)) for n, b in export("a").items()}
    chosen, extra = sources.match_files(files, ROLES)
    assert {r: f.path for r, f in chosen.items()} == {
        "preprocessor": "nemo128.onnx", "encoder_cpu": "encoder-model.int8.onnx", "decoder_cpu": "decoder_joint-model.int8.onnx",
        "vocab": "vocab.txt", "config": "config.json", "encoder_gpu": "encoder-model.onnx", "decoder_gpu": "decoder_joint-model.onnx"}
    # The FP32 encoder's external weights go with it; the FP16 copy and the README are not taken.
    assert [f.path for f in extra["encoder_gpu"]] == ["encoder-model.onnx.data"]
    # Renamed by the publisher, and in a folder: still found.
    renamed = export("a", {"encoder-model.int8.onnx": "onnx/encoder_model.int8.onnx", "vocab.txt": "tokens.txt", "nemo128.onnx": "nemo80.onnx"})
    chosen, _ = sources.match_files({n: sources.RemoteFile(n, len(b), sha(b)) for n, b in renamed.items()}, ROLES)
    assert (chosen["encoder_cpu"].path, chosen["vocab"].path, chosen["preprocessor"].path) == ("onnx/encoder_model.int8.onnx", "tokens.txt", "nemo80.onnx")


# ------------------------------------------------------------------ which version
def hub_with_history() -> Hub:
    hub = Hub()
    hub.add("istupakov/parakeet-tdt-0.6b-v3-onnx", "c1", "2025-08-16", export("old"))
    hub.add("istupakov/parakeet-tdt-0.6b-v3-onnx", "c2", "2026-02-17", export("old"))  # the README changed: same files
    hub.add("istupakov/parakeet-tdt-0.6b-v3-onnx", "c3", "2026-12-16", {k: v for k, v in export("half").items() if "decoder" not in k})  # incomplete
    hub.add("istupakov/parakeet-tdt-0.6b-v3-onnx", "c4", "2026-12-20", export("new"))
    return hub


def test_the_versions_of_a_repository_are_told_apart_by_their_files():
    versions = sources.versions_of(hub_with_history(), "istupakov/parakeet-tdt-0.6b-v3-onnx", ROLES)
    # Newest first; an incomplete version is left out, and one with the same files as a newer one too.
    assert [v.revision for v in versions] == ["c4", "c2"]


def test_a_renamed_repository_is_followed():
    hub = hub_with_history()
    hub.repos["istupakov/parakeet-v3"] = hub.repos.pop("istupakov/parakeet-tdt-0.6b-v3-onnx")
    hub.renamed["istupakov/parakeet-tdt-0.6b-v3-onnx"] = "istupakov/parakeet-v3"
    versions = sources.versions_of(hub, "istupakov/parakeet-tdt-0.6b-v3-onnx", ROLES)
    assert versions and all(v.repo == "istupakov/parakeet-v3" for v in versions)


def test_only_the_trusted_publishers_copies_are_ever_considered():
    hub = Hub()
    # The catalog's repository is gone; the publisher put the model under a new name. A stranger
    # has a copy under the exact old name, and there is a fine-tune with a longer name.
    hub.add("istupakov/parakeet-tdt-0.6b-v3-onnx-ct2", "p1", "2026-12-21", export("moved"))  # (an accepted format suffix)
    hub.add("stranger/parakeet-tdt-0.6b-v3-onnx", "s1", "2026-12-22", export("evil"))
    hub.add("istupakov/parakeet-tdt-0.6b-v3-finetuned-korean", "k1", "2026-12-22", export("ko"))
    found = sources.candidates(hub, CATALOG[V3], ROLES)
    assert [v.repo for v in found] == ["istupakov/parakeet-tdt-0.6b-v3-onnx-ct2"]


def fingerprint(tag: str) -> dict:
    files = export(tag)
    return {"encoder_cpu": sha(files["encoder-model.int8.onnx"]), "decoder_cpu": sha(files["decoder_joint-model.int8.onnx"])}


def test_checked_versions_come_first_and_the_newest_among_equals(monkeypatch, tmp_path):
    hub = hub_with_history()
    versions = sources.versions_of(hub, "istupakov/parakeet-tdt-0.6b-v3-onnx", ROLES)
    learned = sources.Learned(tmp_path)
    # Nothing known about either: the newest.
    monkeypatch.setitem(sources.VERIFIED, V3, ())
    assert [v.revision for v in sources.rank(V3, versions, learned, want_gpu=True)] == ["c4", "c2"]
    # The old one is known to run on the graphics card, the new one is known not to: where there
    # is a graphics card the old one comes first, elsewhere the newest.
    monkeypatch.setitem(sources.VERIFIED, V3, ({"files": fingerprint("old"), "cpu": True, "gpu": True},
                                               {"files": fingerprint("new"), "cpu": True, "gpu": False}))
    assert [v.revision for v in sources.rank(V3, versions, learned, want_gpu=True)] == ["c2", "c4"]
    assert [v.revision for v in sources.rank(V3, versions, learned, want_gpu=False)] == ["c4", "c2"]
    # What this computer found out comes first: a version that did not run is not tried again.
    learned.note(versions[0].fingerprint(), "cpu", False, "does not run")  # (c4, the new export)
    assert [v.revision for v in sources.rank(V3, versions, sources.Learned(tmp_path), want_gpu=False)] == ["c2"]


def test_the_catalog_knows_the_exports_that_were_checked():
    # The export ZHU was benchmarked with runs on both; the one of 2026-12-20 only on the processor.
    v3 = sources.VERIFIED[V3]
    assert [(e["cpu"], e["gpu"]) for e in v3] == [(True, True), (True, False)]
    assert all(len(sha) == 64 for e in sources.VERIFIED["parakeet-tdt-0.6b-v2"] + v3 for sha in e["files"].values())


# ------------------------------------------------------------------ installing
def downloader(tmp_path: Path, hub: Hub, runs, gpu: bool):
    events: list = []
    d = ModelDownloader(tmp_path, events.append, gpu_wanted=lambda: gpu, api=hub, fetch=hub.fetch, runs=runs)
    return d, events


def run(d: ModelDownloader, name: str = V3) -> None:
    d._active = name
    d._run(name)


def test_a_new_installation_gets_a_version_that_works_on_the_graphics_card(monkeypatch, tmp_path):
    hub = hub_with_history()
    monkeypatch.setitem(sources.VERIFIED, V3, ({"files": fingerprint("old"), "cpu": True, "gpu": True},))
    ran: list = []
    d, events = downloader(tmp_path, hub, lambda name, folder, device: ran.append(device), gpu=True)
    run(d)
    assert events[-1].state == "completed" and ran == ["cpu", "directml"]
    assert is_installed(tmp_path, V3) and gpu_ready(tmp_path, V3)
    assert installed_version(tmp_path, V3) == {"repo": "istupakov/parakeet-tdt-0.6b-v3-onnx", "revision": "c2", "gpu": True}
    # The FP16 copy, the README and git's files are never downloaded.
    assert not any(f.endswith((".fp16.onnx", ".md", ".gitattributes")) for _, _, f in hub.fetched)


def test_without_a_graphics_card_only_the_processors_files_are_downloaded(monkeypatch, tmp_path):
    monkeypatch.setitem(sources.VERIFIED, V3, ())
    hub = hub_with_history()
    d, events = downloader(tmp_path, hub, lambda *a: None, gpu=False)
    run(d)
    assert events[-1].state == "completed" and is_installed(tmp_path, V3) and not gpu_ready(tmp_path, V3)
    assert {f for _, _, f in hub.fetched} == {"nemo128.onnx", "encoder-model.int8.onnx", "decoder_joint-model.int8.onnx", "vocab.txt", "config.json"}
    assert installed_version(tmp_path, V3)["revision"] == "c4"  # the newest


def test_graphics_card_files_that_do_not_run_are_taken_away_and_remembered(monkeypatch, tmp_path):
    monkeypatch.setitem(sources.VERIFIED, V3, ())
    hub = Hub()
    hub.add("istupakov/parakeet-tdt-0.6b-v3-onnx", "c4", "2026-12-20", export("new"))

    def runs(name, folder, device):
        if device == "directml":
            raise Unusable("Reshape node failed")

    d, events = downloader(tmp_path, hub, runs, gpu=True)
    run(d)
    folder = tmp_path / V3
    assert events[-1].state == "completed" and is_installed(tmp_path, V3) and not gpu_ready(tmp_path, V3)
    assert not (folder / "encoder-model.onnx.data").exists() and (folder / "encoder-model.int8.onnx").exists()
    version = sources.versions_of(hub, "istupakov/parakeet-tdt-0.6b-v3-onnx", ROLES)[0]
    assert sources.known(V3, version.fingerprint(), sources.Learned(tmp_path)) == {"cpu": True, "gpu": False}
    # Installed again (the model was deleted): the graphics card's files are not fetched again.
    (folder / sources.MANIFEST).unlink()
    hub.fetched.clear()
    d, events = downloader(tmp_path, hub, runs, gpu=True)
    run(d)
    assert events[-1].state == "completed" and not any("encoder-model.onnx" in f for _, _, f in hub.fetched)


def test_a_version_that_does_not_run_gives_way_to_the_next(monkeypatch, tmp_path):
    monkeypatch.setitem(sources.VERIFIED, V3, ())
    hub = hub_with_history()

    def runs(name, folder, device):
        enc = (folder / "encoder-model.int8.onnx").read_bytes()
        if b"new" in enc:
            raise Unusable("wrong input names")

    d, events = downloader(tmp_path, hub, runs, gpu=False)
    run(d)
    assert events[-1].state == "completed" and installed_version(tmp_path, V3)["revision"] == "c2"
    # The files of the version that did not run are not left behind as the installed ones.
    assert b"old" in (tmp_path / V3 / "encoder-model.int8.onnx").read_bytes()


def test_a_file_that_is_not_what_the_repository_lists_is_not_kept(monkeypatch, tmp_path):
    monkeypatch.setitem(sources.VERIFIED, V3, ())
    hub = Hub()
    hub.add("istupakov/parakeet-tdt-0.6b-v3-onnx", "c4", "2026-12-20", export("new"))
    honest = hub.fetch

    def tampered(repo, filename, local_dir, revision):
        path = Path(honest(repo, filename, local_dir, revision))
        if filename == "encoder-model.int8.onnx":
            path.write_bytes(b"something else")
        return str(path)

    events: list = []
    d = ModelDownloader(tmp_path, events.append, api=hub, fetch=tampered, runs=lambda *a: None)
    run(d)
    assert events[-1].state == "failed" and not is_installed(tmp_path, V3)
    assert not (tmp_path / V3 / "encoder-model.int8.onnx").exists()


def test_nothing_found_says_so(tmp_path):
    events: list = []
    d = ModelDownloader(tmp_path, events.append, api=Hub(), fetch=lambda *a, **k: None, runs=lambda *a: None)
    run(d)
    assert events[-1].state == "failed" and "no usable version" in events[-1].message


def test_installations_from_before_manifests_keep_working(tmp_path):
    folder = tmp_path / V3
    folder.mkdir()
    for f in parakeet.REQUIRED_FILES:
        (folder / f).write_bytes(b"x")
    (folder / ".zhu-complete").write_text("istupakov/parakeet-tdt-0.6b-v3-onnx@8f23f0c03c8761650bdb5b40aaf3e40d2c15f1ce")
    assert is_installed(tmp_path, V3) and gpu_ready(tmp_path, V3) and installed_version(tmp_path, V3) is None
    assert parakeet.local_files(folder)["encoder_cpu"] == folder / "encoder-model.int8.onnx"


def test_the_loader_takes_the_files_the_manifest_names(tmp_path):
    folder = tmp_path / V3
    folder.mkdir()
    sources.Manifest(V3, "r", "c", {"encoder_cpu": "onnx/enc.int8.onnx", "vocab": "tokens.txt"}, {}).save(folder)
    files = parakeet.local_files(folder)
    assert files["encoder_cpu"] == folder / "onnx" / "enc.int8.onnx" and files["vocab"] == folder / "tokens.txt"
    assert json.loads((folder / sources.MANIFEST).read_text())["revision"] == "c"
