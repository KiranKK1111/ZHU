"""Speech model catalog, one-time download, and memory-aware selection with fallback.

Two back ends:
* ``whisper``: faster-whisper / CTranslate2 on CUDA (FP16, INT8/FP16) or the CPU (INT8).
* ``parakeet``: NVIDIA Parakeet TDT on ONNX Runtime, on the GPU through DirectML (FP32)
  or on the CPU (INT8). See stt/parakeet.py.

The VRAM figures below are *planning estimates* used before a model is loaded.
The values actually measured on the target hardware are in docs/BENCHMARKS.md
(see benchmarks/stt_benchmark.py). ZHU does not assume a model fits just because
its weights file is smaller than the free VRAM: the estimate includes a runtime
buffer allowance, and a reserve is kept for other applications.
"""

from __future__ import annotations

import logging
import os
import re
import shutil
import threading
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Callable, Optional

from ..system.memory import GPU_LOAD_COMMIT_MB
from . import parakeet, sources

log = logging.getLogger(__name__)

# Parakeet v3 languages (model card of nvidia/parakeet-tdt-0.6b-v3).
PARAKEET_V3_LANGUAGES = ("bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de", "el", "hu", "it", "lv", "lt", "mt",
                         "pl", "pt", "ro", "sk", "sl", "es", "sv", "ru", "uk")


def _fmt_mb(mb: int) -> str:
    return f"{mb / 1024:.1f} GB" if mb >= 1024 else f"{mb} MB"


@dataclass(frozen=True)
class ModelSpec:
    name: str
    repo: str
    label: str
    multilingual: bool
    download_mb: int  # approximate size of everything downloaded
    # Whisper: planning estimates for FP16 and INT8/FP16 on CUDA, incl. decoding buffers (beam 5, 30 s window).
    # Parakeet: vram_fp16_mb is the FP32 DirectML estimate; vram_int8_mb is 0 because INT8 runs on the CPU.
    vram_fp16_mb: int
    vram_int8_mb: int
    notes: str
    backend: str = "whisper"  # whisper | parakeet
    languages: Optional[tuple[str, ...]] = None  # None = every Whisper language
    cpu_ram_mb: int = 0  # Parakeet: host memory needed for CPU (INT8) inference
    # Where the files are looked for (sources.py): other names the repository has had or copies
    # by the same publisher, and the publishers whose repositories are searched for the model's
    # name when none of the named ones has it. Nothing is ever taken from anyone else.
    alternates: tuple[str, ...] = ()
    publishers: tuple[str, ...] = ()
    search: Optional[str] = None
    # Parakeet: what the graphics card's files add to the download, where they are taken.
    gpu_download_mb: int = 0

    @property
    def repos(self) -> tuple[str, ...]:
        return (self.repo, *self.alternates)

    def accepts(self, repo: str) -> bool:
        """A repository found by searching is this model only when its name is the model's name
        (``faster-whisper-large-v3`` is not ``faster-whisper-large-v3-turbo``), with at most a
        suffix that says the format."""
        if not self.search or repo.split("/", 1)[0] not in self.publishers:
            return False
        base = repo.split("/", 1)[-1].lower()
        return re.fullmatch(re.escape(self.search.lower()) + r"(?:[-_](?:ct2|onnx|ctranslate2))*", base) is not None

    @property
    def memory_summary(self) -> str:
        if self.backend == "parakeet":
            return f"GPU (DirectML, FP32) ≈ {_fmt_mb(self.vram_fp16_mb)} VRAM · CPU (INT8) ≈ {_fmt_mb(self.cpu_ram_mb)} RAM"
        return f"Planning estimate {_fmt_mb(self.vram_fp16_mb)} VRAM (FP16), {_fmt_mb(self.vram_int8_mb)} (INT8)"

    def to_dict(self) -> dict:
        d = asdict(self)
        d["languages"] = list(self.languages) if self.languages else None
        d["memory_summary"] = self.memory_summary
        return d


CATALOG: dict[str, ModelSpec] = {
    m.name: m
    for m in [
        ModelSpec("large-v3-turbo", "mobiuslabsgmbh/faster-whisper-large-v3-turbo", "Whisper large-v3 turbo", True, 1620, 2600, 1700,
                  "Recommended for RTX-class GPUs: near large-v3 accuracy with 4 decoder layers (much faster).",
                  alternates=("deepdml/faster-whisper-large-v3-turbo-ct2",), publishers=("Systran", "mobiuslabsgmbh", "deepdml"), search="faster-whisper-large-v3-turbo"),
        ModelSpec("large-v3", "Systran/faster-whisper-large-v3", "Whisper large-v3", True, 3090, 4700, 3000,
                  "Highest accuracy; slower. Needs about 5 GB VRAM free in FP16.", publishers=("Systran", "mobiuslabsgmbh", "deepdml"), search="faster-whisper-large-v3"),
        ModelSpec("distil-large-v3", "Systran/faster-distil-whisper-large-v3", "Distil-Whisper large-v3 (English)", False, 1510, 2400, 1600,
                  "English only; fast; good for clear English speech.", languages=("en",), publishers=("Systran", "mobiuslabsgmbh", "deepdml"), search="faster-distil-whisper-large-v3"),
        ModelSpec("medium", "Systran/faster-whisper-medium", "Whisper medium", True, 1530, 2300, 1500, "Balanced fallback for low VRAM.",
                  publishers=("Systran", "mobiuslabsgmbh", "deepdml"), search="faster-whisper-medium"),
        ModelSpec("small", "Systran/faster-whisper-small", "Whisper small", True, 480, 1000, 700, "CPU-friendly fallback.",
                  publishers=("Systran", "mobiuslabsgmbh", "deepdml"), search="faster-whisper-small"),
        ModelSpec("base", "Systran/faster-whisper-base", "Whisper base", True, 145, 500, 400, "Minimal; lowest accuracy.",
                  publishers=("Systran", "mobiuslabsgmbh", "deepdml"), search="faster-whisper-base"),
        # VRAM: measured peak 2.6 GB on clips up to 12 s; the estimate leaves room for 25 s segments.
        ModelSpec("parakeet-tdt-0.6b-v2", "istupakov/parakeet-tdt-0.6b-v2-onnx", "NVIDIA Parakeet TDT 0.6B v2 (English)", False, 650, 2800, 0,
                  "NVIDIA's English model: very accurate, punctuation and capitalization built in. Uses the GPU through DirectML, "
                  "or runs fast on the CPU. Model by NVIDIA, CC-BY-4.0.",
                  backend="parakeet", languages=("en",), cpu_ram_mb=1500, publishers=("istupakov",), search="parakeet-tdt-0.6b-v2", gpu_download_mb=2400),
        ModelSpec("parakeet-tdt-0.6b-v3", "istupakov/parakeet-tdt-0.6b-v3-onnx", "NVIDIA Parakeet TDT 0.6B v3 (25 European languages)", True, 670, 2800, 0,
                  "Multilingual Parakeet: English plus 24 European languages, detected automatically. Same speed and memory as v2. "
                  "Model by NVIDIA, CC-BY-4.0.",
                  backend="parakeet", languages=PARAKEET_V3_LANGUAGES, cpu_ram_mb=1500, publishers=("istupakov",), search="parakeet-tdt-0.6b-v3", gpu_download_mb=2400),
    ]
}
# Whisper fallback ladder (largest first). Parakeet models are listed separately.
FALLBACK_ORDER = ["large-v3-turbo", "large-v3", "distil-large-v3", "medium", "small", "base"]
PARAKEET_MODELS = [n for n, m in CATALOG.items() if m.backend == "parakeet"]
MODEL_ORDER = FALLBACK_ORDER + PARAKEET_MODELS
_COMPLETE_MARKER = ".zhu-complete"
_WHISPER_FILES = ("model.bin", "config.json", "tokenizer.json")


def required_files(name: str) -> tuple[str, ...]:
    """The files an installation made before manifests (``sources.Manifest``) must hold."""
    return parakeet.REQUIRED_FILES if CATALOG[name].backend == "parakeet" else _WHISPER_FILES


def model_dir(models_root: Path, name: str) -> Path:
    return models_root / name


def _role_scope(backend: str, role: str) -> str:
    return next((r.scope for r in sources.ROLES[backend] if r.name == role), "cpu")


def is_installed(models_root: Path, name: str) -> bool:
    d = model_dir(models_root, name)
    manifest = sources.Manifest.load(d)
    if manifest is not None:
        backend = CATALOG[name].backend
        return bool(manifest.files) and all((d / f).exists() for role, f in manifest.files.items() if _role_scope(backend, role) == "cpu")
    return (d / _COMPLETE_MARKER).exists() and all((d / f).exists() for f in required_files(name))


def gpu_ready(models_root: Path, name: str) -> bool:
    """A Parakeet model can run on the graphics card here: its FP32 files are installed and ran
    (or, in an installation from before manifests, were downloaded with the rest)."""
    d = model_dir(models_root, name)
    manifest = sources.Manifest.load(d)
    if manifest is not None:
        return manifest.gpu and all((d / f).exists() for role, f in manifest.files.items() if _role_scope(CATALOG[name].backend, role) == "gpu")
    return is_installed(models_root, name) and all((d / f).exists() for f in parakeet.GPU_FILES)


def installed_version(models_root: Path, name: str) -> Optional[dict]:
    """Where the installed files came from (repository and version), for the status page."""
    m = sources.Manifest.load(model_dir(models_root, name))
    return {"repo": m.repo, "revision": m.revision, "gpu": m.gpu} if m else None


def installed_models(models_root: Path) -> list[str]:
    return [n for n in MODEL_ORDER if is_installed(models_root, n)]


def supports_language(name: str, language: Optional[str]) -> bool:
    """Whether a model can transcribe ``language`` (None = automatic detection)."""
    langs = CATALOG[name].languages
    if langs is None:
        return True
    if language is None:
        return len(langs) > 1  # an English-only model cannot detect languages
    return language in langs


def delete_model(models_root: Path, name: str) -> None:
    d = model_dir(models_root, name)
    if d.exists():
        shutil.rmtree(d)


@dataclass
class DownloadProgress:
    model: str
    state: str  # queued | downloading | verifying | completed | failed | cancelled
    downloaded_bytes: int = 0
    total_bytes: Optional[int] = None
    message: Optional[str] = None

    def to_dict(self) -> dict:
        return asdict(self)


class Unusable(Exception):
    """The files of a version were downloaded but are not right: their content is not what the
    repository lists, or the model does not run. That version is not tried again here."""


class _Cancelled(Exception):
    pass


def check_runs(name: str, folder: Path, device: str) -> None:
    """Runs the installed model once on a second of silence; raises ``Unusable`` if it does not.
    A file that is the wrong model, or one the runtime cannot run on this device, shows here."""
    import numpy as np

    spec = CATALOG[name]
    try:
        if spec.backend == "parakeet":
            m = parakeet.ParakeetModel(folder, device=device, precision="int8" if device == "cpu" else "float32", cpu_threads=2)
            try:
                m.transcribe(np.zeros(parakeet.SR, dtype=np.float32))
            finally:
                m.close()
        else:
            from faster_whisper import WhisperModel

            m = WhisperModel(str(folder), device="cpu", compute_type="int8", cpu_threads=2)
            list(m.transcribe(np.zeros(16_000, dtype=np.float32), language="en", beam_size=1)[0])
            del m
    except Exception as exc:
        raise Unusable(f"the model does not run on the {'graphics card' if device != 'cpu' else 'processor'}: {str(exc).splitlines()[0][:200]}") from exc


class ModelDownloader:
    """Downloads one model at a time from Hugging Face into %LOCALAPPDATA%\\app.zhu.desktop\\data\\models\\<name>.

    Where the files are, which version and which file is which is worked out each time
    (sources.py), so a renamed repository, a rewritten history or renamed files do not stop it.
    Every file is checked against the SHA-256 the repository lists, and the model is run once
    before it counts as installed (``check_runs``); a version that fails is noted and the next
    one is tried. The graphics card's files of a Parakeet model are taken only where there is a
    graphics card to use them (``gpu_wanted``) and the version is not known not to run there;
    they are kept only if they run.

    The download is resumable (huggingface_hub keeps .incomplete files). Once installed, a
    model is never downloaded again.
    """

    MAX_TRIES = 3  # versions tried before giving up

    def __init__(self, models_root: Path, on_progress: Callable[[DownloadProgress], None],
                 gpu_wanted: Optional[Callable[[], bool]] = None, api: object = None,
                 fetch: Optional[Callable[..., object]] = None, runs: Optional[Callable[[str, Path, str], None]] = None) -> None:
        self.root = models_root
        self._on_progress = on_progress
        self._gpu_wanted = gpu_wanted or (lambda: False)
        self._api, self._fetch, self._runs = api, fetch, runs or check_runs
        self._lock = threading.Lock()
        self._active: Optional[str] = None
        self._cancel = threading.Event()
        self.last: dict[str, DownloadProgress] = {}
        self._counts: dict[str, tuple[int, Optional[int]]] = {}

    @property
    def active(self) -> Optional[str]:
        return self._active

    def start(self, name: str) -> DownloadProgress:
        if name not in CATALOG:
            raise ValueError(f"unknown model {name!r}")
        with self._lock:
            if is_installed(self.root, name):
                p = DownloadProgress(name, "completed", message="already installed")
                self._emit(p)
                return p
            if self._active:
                raise RuntimeError(f"model {self._active} is already downloading")
            self._active = name
            self._cancel.clear()
        p = DownloadProgress(name, "queued", message="Finding the right version…")
        self._emit(p)
        threading.Thread(target=self._run, args=(name,), name=f"download-{name}", daemon=True).start()
        return p

    def cancel(self) -> None:
        self._cancel.set()

    def _emit(self, p: DownloadProgress) -> None:
        self.last[p.model] = p
        self._on_progress(p)

    def _tools(self):
        os.environ.setdefault("HF_HUB_DISABLE_TELEMETRY", "1")
        if self._api is None or self._fetch is None:
            from huggingface_hub import HfApi, hf_hub_download

            self._api = self._api or HfApi()
            self._fetch = self._fetch or hf_hub_download
        return self._api, self._fetch

    def _run(self, name: str) -> None:
        spec = CATALOG[name]
        roles = sources.ROLES[spec.backend]
        target = model_dir(self.root, name)
        try:
            api, _ = self._tools()
            learned = sources.Learned(self.root)
            try:
                want_gpu = spec.backend == "parakeet" and bool(self._gpu_wanted())
            except Exception:
                want_gpu = False
            versions = sources.rank(name, sources.candidates(api, spec, roles), learned, want_gpu)
            if not versions:
                raise RuntimeError(f"no usable version of {spec.label} was found on Hugging Face ({', '.join(spec.repos)})")
            last: Optional[Exception] = None
            for v in versions[: self.MAX_TRIES]:
                try:
                    self._install(name, v, roles, target, learned, want_gpu)
                    return
                except Unusable as exc:
                    log.warning("%s@%s is not usable here: %s", v.repo, v.revision[:8], exc)
                    learned.note(v.fingerprint(), "cpu", False, str(exc))
                    last = exc
            raise RuntimeError(f"none of the versions tried works on this computer ({last})")
        except _Cancelled:
            self._emit(DownloadProgress(name, "cancelled", *self._counts.get(name, (0, None))))
        except Exception as exc:
            log.exception("model download failed")
            self._emit(DownloadProgress(name, "failed", message=f"Download failed: {exc}. Check your internet connection and retry."))
        finally:
            with self._lock:
                self._active = None

    def _download(self, name: str, v: "sources.Version", files: list, target: Path, done: int, total: Optional[int]) -> int:
        """Downloads files of a version into the model's folder and checks each one's SHA-256."""
        _, fetch = self._tools()
        for _, f in files:
            if self._cancel.is_set():
                raise _Cancelled()
            dest = target / f.path
            if dest.exists() and f.size and dest.stat().st_size == f.size and (not f.sha256 or sources.sha256_of(dest) == f.sha256):
                done += f.size
                continue
            if dest.exists():
                dest.unlink()  # another version's file of the same name
            watcher = _SizeWatcher(target, lambda b: self._emit(DownloadProgress(name, "downloading", done + b, total)))
            watcher.start()
            try:
                fetch(v.repo, f.path, local_dir=str(target), revision=v.revision)
            finally:
                watcher.stop()
            if not dest.exists():
                raise RuntimeError(f"{f.path} was not saved")
            if f.sha256 and sources.sha256_of(dest) != f.sha256:
                dest.unlink()
                raise Unusable(f"{f.path} does not hold what {v.repo} lists for it")
            done += f.size or dest.stat().st_size
            self._counts[name] = (done, total)
            self._emit(DownloadProgress(name, "downloading", done, total))
        return done

    def _install(self, name: str, v: "sources.Version", roles, target: Path, learned: "sources.Learned", want_gpu: bool) -> None:
        known = sources.known(name, v.fingerprint(), learned)
        cpu_files = v.files_for("cpu", roles)
        gpu_files = v.files_for("gpu", roles) if want_gpu and known["gpu"] is not False else []
        total = sum(f.size or 0 for _, f in cpu_files + gpu_files) or None
        log.info("%s: installing %s@%s (%s files, %s MB; known: %s)", name, v.repo, v.revision[:8], len(cpu_files) + len(gpu_files),
                 (total or 0) // 1_000_000, known)
        target.mkdir(parents=True, exist_ok=True)
        # Whatever was installed before is not installed while this one is being put in.
        (target / sources.MANIFEST).unlink(missing_ok=True)
        (target / _COMPLETE_MARKER).unlink(missing_ok=True)
        self._emit(DownloadProgress(name, "downloading", 0, total))
        done = self._download(name, v, cpu_files, target, 0, total)
        self._emit(DownloadProgress(name, "verifying", done, total))
        manifest = sources.Manifest(name, v.repo, v.revision, {r: f.path for r, f in v.files.items() if _role_scope(CATALOG[name].backend, r) == "cpu"},
                                    {r: f.sha256 for r, f in v.files.items() if f.sha256})
        manifest.save(target)  # (the model must be found by its manifest to be run)
        try:
            self._runs(name, target, "cpu")
        except Unusable:
            (target / sources.MANIFEST).unlink(missing_ok=True)
            raise
        learned.note(v.fingerprint(), "cpu", True)
        if gpu_files:
            done = self._download(name, v, gpu_files, target, done, total)
            self._emit(DownloadProgress(name, "verifying", done, total))
            gpu_manifest = sources.Manifest(**{**manifest.__dict__, "files": {**manifest.files, **{r: f.path for r, f in v.files.items() if _role_scope(CATALOG[name].backend, r) == "gpu"}}, "gpu": True})
            gpu_manifest.save(target)
            try:
                self._runs(name, target, "directml")
                learned.note(v.fingerprint(), "gpu", True)
                manifest = gpu_manifest
            except Unusable as exc:
                # The processor's files are right; the graphics card's are not: they go.
                log.warning("%s@%s does not run on the graphics card: %s", v.repo, v.revision[:8], exc)
                learned.note(v.fingerprint(), "gpu", False, str(exc))
                for _, f in gpu_files:
                    (target / f.path).unlink(missing_ok=True)
                manifest.save(target)
        self._emit(DownloadProgress(name, "completed", done, total, message=f"{v.repo} @ {v.revision[:8]}" + (" · graphics card" if manifest.gpu else "")))


class _SizeWatcher(threading.Thread):
    """Reports bytes of the in-progress download by watching .incomplete files."""

    def __init__(self, root: Path, report: Callable[[int], None]) -> None:
        super().__init__(daemon=True)
        self.root, self.report = root, report
        self._stop_evt = threading.Event()

    def run(self) -> None:
        while not self._stop_evt.wait(0.5):
            size = 0
            for p in self.root.rglob("*.incomplete"):
                try:
                    size += p.stat().st_size
                except OSError:
                    pass
            self.report(size)

    def stop(self) -> None:
        self._stop_evt.set()


@dataclass(frozen=True)
class Selection:
    model: str
    device: str  # cuda | directml | cpu
    compute_type: str  # Whisper: float16 | int8_float16 | int8. Parakeet: float32 | int8
    reason: str


def select_model(
    preferred: str,
    installed: list[str],
    cuda_available: bool,
    vram_free_mb: Optional[int],
    budget_mb: int,
    reserve_mb: int = 768,
    device_pref: str = "auto",  # auto | cuda (= GPU) | cpu
    compute_pref: str = "auto",  # auto | float16 | int8_float16 | int8
    cuda_compute_types: Optional[list[str]] = None,
    language: Optional[str] = "en",
    directml: bool = True,
    commit_free_mb: Optional[int] = None,
    gpu_models: Optional[set[str]] = None,  # Parakeet models that can run on the graphics card here (gpu_ready); None = all
) -> Optional[Selection]:
    """Pick the best installed model that fits the VRAM budget. Falls back down the ladder, then to CPU.

    The preferred model is always tried first. Fallback models must support ``language``.
    Parakeet runs on the GPU through DirectML only when an NVIDIA GPU with enough free VRAM is
    present and at least GPU_LOAD_COMMIT_MB of host commit is free (a DirectML load peaks at about
    3.5 GB); otherwise a preferred Parakeet model runs on the CPU with INT8 weights.
    """
    if not installed:
        return None
    ordered = [preferred] + [m for m in MODEL_ORDER if m != preferred]
    candidates = [m for m in ordered if m in installed and (m == preferred or supports_language(m, language))]
    use_gpu = cuda_available and device_pref != "cpu"
    reason = "CUDA unavailable" if not cuda_available else ("CPU requested" if device_pref == "cpu" else "insufficient VRAM for any installed model")
    if use_gpu:
        available = budget_mb if vram_free_mb is None else min(budget_mb, max(0, vram_free_mb - reserve_mb))
        types = cuda_compute_types or ["float16", "int8_float16"]
        compute_order = [compute_pref] if compute_pref not in ("auto", "int8") else ["float16", "int8_float16"]
        for m in candidates:
            spec = CATALOG[m]
            if spec.backend == "parakeet":
                need_commit = GPU_LOAD_COMMIT_MB.get(m, 0)
                if compute_pref == "int8":
                    blocker = "INT8 requested (runs on the CPU)"
                elif not directml:
                    blocker = "DirectML unavailable"
                elif gpu_models is not None and m not in gpu_models:
                    blocker = "its files for the graphics card are not installed (or did not run there)"
                elif spec.vram_fp16_mb > available:
                    blocker = f"needs {spec.vram_fp16_mb} MB VRAM, {available} MB available"
                elif commit_free_mb is not None and commit_free_mb < need_commit:
                    blocker = f"needs about {need_commit} MB of free memory to load on the GPU, {commit_free_mb} MB free"
                else:
                    why = "preferred model" if m == preferred else f"fallback: {preferred} needs more than {available} MB available"
                    return Selection(m, "directml", "float32", why)
                if m == preferred and device_pref != "cuda":
                    return Selection(m, "cpu", "int8", f"CPU (INT8): {blocker}")
                continue
            for ct in compute_order:
                if ct not in types:
                    continue
                need = spec.vram_fp16_mb if ct == "float16" else spec.vram_int8_mb
                if need <= available:
                    why = "preferred model" if m == preferred else f"fallback: {preferred} needs more than {available} MB available"
                    return Selection(m, "cuda", ct, why)
        if device_pref == "cuda":
            return None
    pref_spec = CATALOG.get(preferred)
    if pref_spec is not None and pref_spec.backend == "parakeet" and preferred in installed:
        return Selection(preferred, "cpu", "int8", reason)
    # On the CPU, Parakeet INT8 is about 10x faster than Whisper small and far more robust in heavy
    # noise (4.5% vs 12% WER at 0 dB); clean-speech WER is similar (docs/BENCHMARKS.md).
    cpu_pref = PARAKEET_MODELS + ["small", "base", "medium", "distil-large-v3", "large-v3-turbo"]
    cpu_order = [m for m in cpu_pref if m in candidates]
    if preferred in installed and preferred in ("small", "base"):
        cpu_order.insert(0, preferred)
    m = cpu_order[0] if cpu_order else candidates[0]
    return Selection(m, "cpu", "int8", reason)
