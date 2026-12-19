"""Zero-GPU Push-to-Talk (PTT) voice state machine with half-duplex TTS ducking."""

from __future__ import annotations

import time
from collections.abc import Callable
from dataclasses import dataclass
from enum import Enum

from bob_pilot.host.safety import EmergencyStopError, KillSwitch


class VoiceState(str, Enum):
    IDLE = "idle"
    LISTENING_PTT = "listening_ptt"
    TRANSCRIBING = "transcribing"
    FOLLOW_UP_WINDOW = "follow_up_window"
    MUTED_TTS_DUCKING = "muted_tts_ducking"


@dataclass(frozen=True)
class VoiceUtteranceResult:
    ok: bool
    state: VoiceState
    transcript: str = ""
    reason: str = ""


class VoicePttController:
    """Pure-stdlib PTT controller: 0 standby tokens, half-duplex TTS ducking, 10s follow-up."""

    def __init__(self, kill_switch: KillSwitch, *, follow_up_seconds: float = 10.0) -> None:
        self.kill_switch = kill_switch
        self.follow_up_seconds = max(0.0, float(follow_up_seconds))
        self.state: VoiceState = VoiceState.IDLE
        self._follow_up_until: float = 0.0
        self._is_tts_playing: bool = False

    def enter_tts_playback(self) -> None:
        self._is_tts_playing = True
        self.state = VoiceState.MUTED_TTS_DUCKING

    def exit_tts_playback(self, *, now: float | None = None) -> None:
        self._is_tts_playing = False
        ts = time.monotonic() if now is None else now
        if ts < self._follow_up_until:
            self.state = VoiceState.FOLLOW_UP_WINDOW
        else:
            self.state = VoiceState.IDLE

    def check_follow_up_active(self, *, now: float | None = None) -> bool:
        if self.kill_switch.is_triggered or self._is_tts_playing:
            return False
        ts = time.monotonic() if now is None else now
        if self.state == VoiceState.FOLLOW_UP_WINDOW and ts < self._follow_up_until:
            return True
        if self.state == VoiceState.FOLLOW_UP_WINDOW and ts >= self._follow_up_until:
            self.state = VoiceState.IDLE
        return False

    def press_ptt(self, *, now: float | None = None) -> VoiceUtteranceResult:
        try:
            self.kill_switch.assert_active()
        except EmergencyStopError as exc:
            self.state = VoiceState.IDLE
            return VoiceUtteranceResult(ok=False, state=self.state, reason=str(exc))

        if self._is_tts_playing:
            return VoiceUtteranceResult(
                ok=False,
                state=VoiceState.MUTED_TTS_DUCKING,
                reason="muted during TTS playback (half-duplex ducking)",
            )
        _ = now
        self.state = VoiceState.LISTENING_PTT
        return VoiceUtteranceResult(ok=True, state=self.state, reason="listening")

    def release_ptt(
        self,
        audio_bytes: bytes,
        transcribe_fn: Callable[[bytes], str],
        *,
        now: float | None = None,
    ) -> VoiceUtteranceResult:
        try:
            self.kill_switch.assert_active()
        except EmergencyStopError as exc:
            self.state = VoiceState.IDLE
            return VoiceUtteranceResult(ok=False, state=self.state, reason=str(exc))

        if self.state != VoiceState.LISTENING_PTT:
            return VoiceUtteranceResult(ok=False, state=self.state, reason="PTT was not active")

        if not audio_bytes:
            self.state = VoiceState.IDLE
            return VoiceUtteranceResult(ok=False, state=self.state, reason="empty audio buffer")

        self.state = VoiceState.TRANSCRIBING
        try:
            text = transcribe_fn(audio_bytes).strip()
        except Exception as exc:
            self.state = VoiceState.IDLE
            return VoiceUtteranceResult(ok=False, state=self.state, reason=f"stt_error: {exc}")

        # Re-check emergency stop and TTS ducking after blocking transcription returns.
        if self.kill_switch.is_triggered:
            self._follow_up_until = 0.0
            self.state = VoiceState.IDLE
            return VoiceUtteranceResult(ok=False, state=self.state, reason="aborted during transcription")
        if self._is_tts_playing:
            self.state = VoiceState.MUTED_TTS_DUCKING
            return VoiceUtteranceResult(ok=False, state=self.state, reason="discarded during TTS playback")

        if not text:
            self.state = VoiceState.IDLE
            return VoiceUtteranceResult(ok=False, state=self.state, reason="empty transcript")

        ts = time.monotonic() if now is None else now
        self._follow_up_until = ts + self.follow_up_seconds
        self.state = VoiceState.FOLLOW_UP_WINDOW if self.follow_up_seconds > 0 else VoiceState.IDLE
        return VoiceUtteranceResult(ok=True, state=self.state, transcript=text, reason="ok")
