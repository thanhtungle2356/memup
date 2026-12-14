/* Audio playback module for memup — Memrise MP3 (no-referrer, 3s timeout) + Web Speech API TTS fallback. */

const MEMRISE_TIMEOUT_MS = 3000;

let _config = {
  accent: "us",
  source: "memrise",
};

let _voices = [];
let _voicesReadyPromise = null;
let _currentAudio = null;
let _userGestureSeen = false;
let _lastVoiceNotice = "";

function hasSpeechSynthesis() {
  return (
    typeof window !== "undefined" &&
    typeof window.speechSynthesis !== "undefined" &&
    typeof window.SpeechSynthesisUtterance !== "undefined"
  );
}

function loadVoicesNow() {
  if (!hasSpeechSynthesis()) return [];
  const list = window.speechSynthesis.getVoices() || [];
  if (list.length > 0) {
    _voices = list;
  }
  return _voices;
}

function ensureVoicesLoaded() {
  if (!hasSpeechSynthesis()) return Promise.resolve([]);
  const existing = loadVoicesNow();
  if (existing.length > 0) return Promise.resolve(existing);

  if (!_voicesReadyPromise) {
    _voicesReadyPromise = new Promise((resolve) => {
      let settled = false;
      const done = () => {
        if (settled) return;
        settled = true;
        resolve(loadVoicesNow());
      };

      try {
        window.speechSynthesis.addEventListener("voiceschanged", done, {
          once: true,
        });
      } catch {
        window.speechSynthesis.onvoiceschanged = done;
      }

      setTimeout(done, 1200);
    });
  }
  return _voicesReadyPromise;
}

function normalizeAccent(accent) {
  return String(accent || _config.accent || "us").toLowerCase() === "gb"
    ? "gb"
    : "us";
}

function targetLangTag(accent) {
  return normalizeAccent(accent) === "gb" ? "en-gb" : "en-us";
}

function selectEnglishVoice(voices, accent) {
  const want = targetLangTag(accent);
  const enVoices = voices.filter((v) =>
    String(v.lang || "").toLowerCase().startsWith("en")
  );
  if (enVoices.length === 0) {
    _lastVoiceNotice = "Thiết bị không có giọng đọc tiếng Anh.";
    return null;
  }

  // Exact match (e.g. en-US or en_US)
  const exact = enVoices.find(
    (v) => String(v.lang || "").toLowerCase().replace("_", "-") === want
  );
  if (exact) {
    _lastVoiceNotice = "";
    return exact;
  }

  // Fallback to any en-* voice
  const fallback = enVoices[0];
  _lastVoiceNotice = `Không có giọng ${
    normalizeAccent(accent) === "gb" ? "Anh-Anh (UK)" : "Anh-Mỹ (US)"
  }, đang dùng giọng ${fallback.lang || "en"}.`;
  return fallback;
}

function stopCurrentAudio() {
  if (_currentAudio) {
    try {
      _currentAudio.pause();
      _currentAudio.src = "";
    } catch {
      // ignore cleanup errors
    }
    _currentAudio = null;
  }
  if (hasSpeechSynthesis()) {
    try {
      window.speechSynthesis.cancel();
    } catch {
      // ignore
    }
  }
}

function playMemriseUrl(audioUrl) {
  return new Promise((resolve) => {
    if (!audioUrl || typeof Audio === "undefined") {
      resolve(false);
      return;
    }

    stopCurrentAudio();
    const audio = new Audio();
    audio.setAttribute("referrerpolicy", "no-referrer");
    audio.preload = "auto";
    audio.src = audioUrl;
    _currentAudio = audio;

    let settled = false;
    const finish = (ok) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (!ok) {
        try {
          audio.pause();
          audio.src = "";
        } catch {
          // ignore
        }
        if (_currentAudio === audio) _currentAudio = null;
      }
      resolve(ok);
    };

    const timer = setTimeout(() => finish(false), MEMRISE_TIMEOUT_MS);

    audio.addEventListener("playing", () => finish(true), { once: true });
    audio.addEventListener("error", () => finish(false), { once: true });
    audio.addEventListener("stalled", () => finish(false), { once: true });

    try {
      const p = audio.play();
      if (p && typeof p.then === "function") {
        p.then(() => {
          // Some browsers resolve play() immediately when playback begins.
          finish(true);
        }).catch(() => finish(false));
      }
    } catch {
      finish(false);
    }
  });
}

async function speakWithTts(text, accent) {
  if (!text || !hasSpeechSynthesis()) {
    _lastVoiceNotice = "Thiết bị không có giọng đọc tiếng Anh.";
    return "none";
  }

  const voices = await ensureVoicesLoaded();
  const voice = selectEnglishVoice(voices, accent);
  if (!voice) {
    return "none";
  }

  stopCurrentAudio();
  return new Promise((resolve) => {
    try {
      const utter = new window.SpeechSynthesisUtterance(String(text));
      utter.voice = voice;
      utter.lang = voice.lang || targetLangTag(accent);
      utter.rate = 0.96;

      let settled = false;
      const done = (res) => {
        if (settled) return;
        settled = true;
        resolve(res);
      };

      utter.onstart = () => done("tts");
      utter.onend = () => done("tts");
      utter.onerror = () => done("none");

      window.speechSynthesis.speak(utter);
      // Fallback resolve in case browser does not emit onstart promptly.
      setTimeout(() => done("tts"), 400);
    } catch {
      resolve("none");
    }
  });
}

export function markUserGesture() {
  _userGestureSeen = true;
}

export function hasUserGesture() {
  return _userGestureSeen;
}

export function getLastVoiceNotice() {
  return _lastVoiceNotice;
}

export function initAudio({ accent = "us", source = "memrise" } = {}) {
  _config = {
    accent: normalizeAccent(accent),
    source: String(source || "memrise").toLowerCase() === "tts" ? "tts" : "memrise",
  };
  ensureVoicesLoaded();
}

export function ttsAvailable() {
  const voices = loadVoicesNow();
  return voices.some((v) => String(v.lang || "").toLowerCase().startsWith("en"));
}

export async function waitForTtsAvailability() {
  const voices = await ensureVoicesLoaded();
  return voices.some((v) => String(v.lang || "").toLowerCase().startsWith("en"));
}

/**
 * Play a word: tries Memrise audio first (when source === 'memrise' and audioUrl is set,
 * 3s timeout), falling back to browser TTS.
 * Returns Promise<'memrise' | 'tts' | 'none'>.
 */
export async function playWord({ word, audioUrl = null, accent = null } = {}) {
  if (_config.source === "memrise" && audioUrl) {
    const ok = await playMemriseUrl(audioUrl);
    if (ok) {
      _lastVoiceNotice = "";
      return "memrise";
    }
  }
  return speakWithTts(word, accent || _config.accent);
}

/**
 * Speak an example sentence or explicit accent word via browser TTS.
 * Returns Promise<'tts' | 'none'>.
 */
export async function speakSentence(text, accent = null) {
  return speakWithTts(text, accent || _config.accent);
}
