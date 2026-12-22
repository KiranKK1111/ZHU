"""VAD segmenter integration test on real (SAPI-synthesized) speech.

Audio comes from `benchmarks/stt_benchmark.py` (generated on Windows); skipped if absent.
"""

from __future__ import annotations

from pathlib import Path

import numpy as np
import pytest

AUDIO = Path(__file__).resolve().parents[1] / "benchmarks" / "audio"
A, B = AUDIO / "clear-q-short.wav", AUDIO / "clear-q-ll.wav"


@pytest.mark.skipif(not (A.exists() and B.exists()), reason="benchmark audio not generated")
def test_two_utterances_give_two_segments():
    from zhu_engine.vad.segmenter import Segmenter, VadConfig

    from benchmarks.stt_benchmark import read_wav

    a, b = read_wav(A), read_wav(B)
    gap = np.zeros(16000 * 2, np.float32)
    stream = np.concatenate([gap[:8000], a, gap, b, gap])
    starts, ends = [], []
    seg = Segmenter("system", VadConfig(), lambda s: starts.append(s.start_sample), lambda s: None, lambda s: ends.append((s.start_sample, s.end_sample)))
    for i in range(0, stream.size, 320):  # 20 ms blocks, like the capture worker
        seg.feed(stream[i : i + 320], i)
    seg.flush()
    assert len(starts) == 2 and len(ends) == 2
    # First segment starts near the real speech onset (0.5 s, minus pre-roll), ends before the second begins.
    assert 0 <= ends[0][0] <= 8000 + 1600
    assert ends[0][1] < ends[1][0]
    # Second segment starts within ~0.5 s of where utterance B really starts.
    b_start = 8000 + a.size + gap.size
    assert abs(ends[1][0] - b_start) < 8000


@pytest.mark.skipif(not A.exists(), reason="benchmark audio not generated")
def test_a_segment_says_how_long_the_speaker_has_been_silent():
    from zhu_engine.vad.segmenter import Segmenter, VadConfig

    from benchmarks.stt_benchmark import read_wav

    stream = np.concatenate([np.zeros(8000, np.float32), read_wav(A), np.zeros(16000, np.float32)])
    seen: list[int] = []
    seg = Segmenter("system", VadConfig(), lambda s: None, lambda s: seen.append(s.silence_ms), lambda s: None)
    for i in range(0, stream.size, 320):
        seg.feed(stream[i : i + 320], i)
    cfg = VadConfig()
    # Speaking, then silent for longer and longer, and never as long as ends the segment.
    assert seen and seen[0] == 0
    assert max(seen) > cfg.min_silence_ms // 2
    assert all(ms < cfg.min_silence_ms for ms in seen)


def test_no_partial_is_started_that_would_hold_up_the_final_decode():
    from zhu_engine.session import partial_due
    from zhu_engine.vad.segmenter import SpeechSegment

    def seg(seconds: float, silence_ms: int) -> SpeechSegment:
        return SpeechSegment("system", 0, 0, [np.zeros(int(16000 * seconds), np.float32)], silence_ms=silence_ms)

    # At the interval while the speaker goes on; not before.
    assert partial_due(seg(3, 0), 10.0, 10.5, 500, 550, 0.05)
    assert not partial_due(seg(3, 0), 10.0, 10.3, 500, 550, 0.05)
    # Just gone silent, and a short segment decodes long before it can end: still decoded.
    assert partial_due(seg(3, 100), 10.0, 10.5, 500, 550, 0.05)
    # A long one would still be running when the segment ends: its final decode would wait.
    assert not partial_due(seg(20, 100), 10.0, 10.5, 500, 550, 0.05)
    # About to end: nothing is started any more.
    assert not partial_due(seg(3, 480), 10.0, 10.5, 500, 550, 0.05)
    # No decode measured yet: a cautious guess is used.
    assert not partial_due(seg(6, 0 + 200), 10.0, 10.5, 500, 550, None)


def test_a_partial_with_too_little_audio_is_not_queued(tmp_path):
    from zhu_engine.questions.types import AudioSource
    from zhu_engine.stt.models import Selection
    from zhu_engine.stt.transcriber import SttOptions, Transcriber

    tr = Transcriber(tmp_path, Selection("parakeet-tdt-0.6b-v3", "cpu", "int8", "test"), SttOptions(), lambda *_: None, lambda *_: None)
    short = np.zeros(16000 * (tr.options.partial_min_audio_ms - 100) // 1000, np.float32)
    enough = np.zeros(16000 * (tr.options.partial_min_audio_ms + 100) // 1000, np.float32)
    # (Not started: nothing is decoded, only queued.)
    assert tr.submit("s1", AudioSource.SYSTEM, short, 0, False, 1) is False
    assert tr.submit("s1", AudioSource.SYSTEM, enough, 0, False, 2) is True
    assert tr.submit("s1", AudioSource.SYSTEM, short, 0, True, 1001) is True  # a final always is


def test_a_changed_default_reaches_stored_settings_once():
    from zhu_engine.settings import DEFAULTS_VERSION, EngineSettings, upgrade_stored_defaults

    old = EngineSettings().model_dump()
    old["transcription"]["partial_interval_ms"] = 700  # the default it was stored with
    new, moved = upgrade_stored_defaults(old, 1)
    assert moved and EngineSettings.model_validate(new).transcription.partial_interval_ms == EngineSettings().transcription.partial_interval_ms
    # A value that was chosen stays; and so does 700 chosen after the change.
    chosen = EngineSettings().model_dump()
    chosen["transcription"]["partial_interval_ms"] = 1200
    assert upgrade_stored_defaults(chosen, 1) == (chosen, False)
    again = EngineSettings().model_dump()
    again["transcription"]["partial_interval_ms"] = 700
    assert upgrade_stored_defaults(again, DEFAULTS_VERSION) == (again, False)
    assert upgrade_stored_defaults({}, None) == ({}, False)
