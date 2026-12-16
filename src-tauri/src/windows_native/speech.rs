use crate::models::VoiceDeviceInfo;
use base64::Engine;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

pub struct NativeAudioRecorder {
    child: Mutex<Option<(Child, PathBuf)>>,
}

impl Default for NativeAudioRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeAudioRecorder {
    pub fn new() -> Self {
        Self {
            child: Mutex::new(None),
        }
    }

    pub fn start(&self) -> Result<(), String> {
        let mut guard = self.child.lock().map_err(|e| e.to_string())?;
        if let Some((mut old, path)) = guard.take() {
            let _ = old.kill();
            let _ = old.wait();
            let _ = std::fs::remove_file(path);
        }

        let wav_path = std::env::temp_dir().join(format!("skydesk_ptt_{}.wav", std::process::id()));
        let _ = std::fs::remove_file(&wav_path);

        #[cfg(target_os = "linux")]
        {
            let child = Command::new("arecord")
                .args(["-q", "-f", "S16_LE", "-r", "16000", "-c", "1", "-t", "wav"])
                .arg(&wav_path)
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| format!("Failed to start Linux microphone recorder (arecord): {e}"))?;
            *guard = Some((child, wav_path));
            Ok(())
        }

        #[cfg(not(target_os = "linux"))]
        {
            Err("Native backend recorder fallback is only used on Linux; WebView mic handles Windows.".into())
        }
    }

    pub fn stop_and_encode_base64(&self) -> Result<String, String> {
        let mut guard = self.child.lock().map_err(|e| e.to_string())?;
        let Some((mut child, wav_path)) = guard.take() else {
            return Err("No active native audio recording.".into());
        };

        #[cfg(unix)]
        {
            let pid = child.id().to_string();
            let _ = Command::new("kill").args(["-INT", &pid]).status();
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
        let _ = child.kill();
        let _ = child.wait();

        let bytes = std::fs::read(&wav_path)
            .map_err(|e| format!("Recorded audio file unavailable: {e}"))?;
        let _ = std::fs::remove_file(&wav_path);
        if bytes.len() <= 44 {
            return Err("No microphone audio captured.".into());
        }
        Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
    }
}

#[cfg(not(windows))]
fn try_edge_tts_wav_bytes(text: &str, rate: f32) -> Option<Vec<u8>> {
    let home = std::env::var("HOME").ok()?;
    let venv_bin = PathBuf::from(&home)
        .join(".local/share/com.skydesk.companion/tts_venv/bin/edge-tts");
    let edge_bin = if venv_bin.exists() {
        venv_bin.to_string_lossy().to_string()
    } else {
        "edge-tts".to_string()
    };

    let pct = ((rate - 1.0) * 100.0).round().clamp(-40.0, 60.0) as i32;
    let rate_arg = if pct >= 0 {
        format!("+{pct}%")
    } else {
        format!("{pct}%")
    };

    let id = format!(
        "{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let mp3_path = std::env::temp_dir().join(format!("skydesk_edge_{id}.mp3"));
    let wav_path = std::env::temp_dir().join(format!("skydesk_edge_{id}.wav"));

    let ok_edge = Command::new(&edge_bin)
        .args([
            "--voice",
            "en-US-AriaNeural",
            "--rate",
            &rate_arg,
            "--text",
            text,
            "--write-media",
        ])
        .arg(&mp3_path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if !ok_edge || !mp3_path.exists() {
        let _ = std::fs::remove_file(&mp3_path);
        return None;
    }

    let ok_ff = Command::new("ffmpeg")
        .args(["-y", "-i"])
        .arg(&mp3_path)
        .args(["-ar", "24000", "-ac", "1", "-f", "wav"])
        .arg(&wav_path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    let _ = std::fs::remove_file(&mp3_path);
    if !ok_ff || !wav_path.exists() {
        let _ = std::fs::remove_file(&wav_path);
        return None;
    }
    let bytes = std::fs::read(&wav_path).ok();
    let _ = std::fs::remove_file(&wav_path);
    bytes.filter(|b| b.len() > 44)
}

/// Synthesizes speech into raw WAV bytes (for WebView AudioContext + AnalyserNode playback or direct OS playback).
pub fn synthesize_speech_wav_bytes(
    text: &str,
    voice_name: &str,
    rate: f32,
) -> Result<Vec<u8>, String> {
    let clean = text.trim();
    if clean.is_empty() {
        return Err("Empty speech text".into());
    }

    #[cfg(not(windows))]
    if let Some(edge_wav) = try_edge_tts_wav_bytes(clean, rate) {
        return Ok(edge_wav);
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        let sapi_rate = ((rate - 1.0) * 6.0).round().clamp(-10.0, 10.0) as i32;
        let escaped_text = clean.replace('\'', "''");
        let voice_select = if voice_name != "default" && !voice_name.is_empty() {
            format!(
                "try {{ $s.SelectVoice('{}') }} catch {{}}; ",
                voice_name.replace('\'', "''")
            )
        } else {
            String::new()
        };

        let script = format!(
            "Add-Type -AssemblyName System.Speech; \
             $ms = New-Object System.IO.MemoryStream; \
             $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
             {voice_select}$s.Rate = {sapi_rate}; \
             $s.SetOutputToWaveStream($ms); \
             $s.Speak('{escaped_text}'); \
             $s.Dispose(); \
             [Convert]::ToBase64String($ms.ToArray())"
        );

        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let out = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Failed to synthesize Windows SAPI WAV: {e}"))?;

        if !out.status.success() {
            return Err(format!(
                "Windows SAPI TTS failed: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        let b64 = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|e| format!("Invalid SAPI WAV base64: {e}"));
    }

    #[cfg(not(windows))]
    {
        let wpm = (165.0 * rate).round().clamp(90.0, 320.0) as i32;
        let voice_arg = if voice_name != "default" && !voice_name.is_empty() {
            voice_name.to_string()
        } else {
            "en-us+f3".to_string()
        };

        let py_script = r#"
import ctypes, ctypes.util, sys, wave, io

text = sys.stdin.read().encode("utf-8")
voice = sys.argv[1].encode("utf-8")
wpm = int(sys.argv[2])

lib_path = ctypes.util.find_library("espeak-ng") or "/usr/lib/x86_64-linux-gnu/libespeak-ng.so.1"
lib = ctypes.CDLL(lib_path)
sr = lib.espeak_Initialize(2, 0, None, 0)
if sr <= 0:
    sys.stderr.write("espeak_Initialize failed\n")
    sys.exit(2)

lib.espeak_SetParameter(1, wpm, 0)
lib.espeak_SetParameter(3, 55, 0)
if lib.espeak_SetVoiceByName(voice) != 0:
    if lib.espeak_SetVoiceByName(b"en-us+f3") != 0:
        lib.espeak_SetVoiceByName(b"en")

chunks = []
CB = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.POINTER(ctypes.c_short), ctypes.c_int, ctypes.c_void_p)
def on_synth(wav_ptr, n, _ev):
    if n > 0 and wav_ptr:
        arr = ctypes.cast(wav_ptr, ctypes.POINTER(ctypes.c_int16 * n)).contents
        chunks.append(bytes(arr))
    return 0

cb = CB(on_synth)
lib.espeak_SetSynthCallback(cb)
lib.espeak_Synth(text, len(text) + 1, 0, 0, 0, 1, None, None)
lib.espeak_Synchronize()

buf = io.BytesIO()
with wave.open(buf, "wb") as w:
    w.setnchannels(1)
    w.setsampwidth(2)
    w.setframerate(sr)
    w.writeframes(b"".join(chunks))

sys.stdout.buffer.write(buf.getvalue())
"#;

        let mut child = Command::new("python3")
            .args(["-c", py_script, &voice_arg, &wpm.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn espeak-ng synthesizer: {e}"))?;

        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            let _ = stdin.write_all(clean.as_bytes());
        }
        let out = child
            .wait_with_output()
            .map_err(|e| format!("Failed waiting for TTS synthesizer: {e}"))?;

        if !out.status.success() || out.stdout.len() <= 44 {
            return Err(format!(
                "Linux espeak-ng TTS synthesis failed: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        Ok(out.stdout)
    }
}

pub fn synthesize_speech_wav_base64(
    text: &str,
    voice_name: &str,
    rate: f32,
) -> Result<String, String> {
    let bytes = synthesize_speech_wav_bytes(text, voice_name, rate)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// Speaks text directly through OS audio output (`aplay` on Linux / `System.Speech` on Windows).
pub fn speak_offline_native(text: &str, voice_name: &str, rate: f32) -> Result<(), String> {
    let clean = text.trim();
    if clean.is_empty() {
        return Ok(());
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        let sapi_rate = ((rate - 1.0) * 6.0).round().clamp(-10.0, 10.0) as i32;
        let escaped_text = clean.replace('\'', "''");
        let voice_select = if voice_name != "default" && !voice_name.is_empty() {
            format!(
                "try {{ $s.SelectVoice('{}') }} catch {{}}; ",
                voice_name.replace('\'', "''")
            )
        } else {
            String::new()
        };

        let script = format!(
            "Add-Type -AssemblyName System.Speech; \
             $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
             {voice_select}$s.Rate = {sapi_rate}; \
             $s.Speak('{escaped_text}'); \
             $s.Dispose()"
        );

        const CREATE_NO_WINDOW: u32 = 0x08000000;
        Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("Failed to start Windows SAPI TTS: {e}"))?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        stop_offline_native();
        let wav_bytes = synthesize_speech_wav_bytes(clean, voice_name, rate)?;
        let mut child = Command::new("aplay")
            .args(["-q", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to launch aplay for TTS playback: {e}"))?;

        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            let _ = stdin.write_all(&wav_bytes);
        }
        let out = child
            .wait_with_output()
            .map_err(|e| format!("aplay playback failed: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "aplay error: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        Ok(())
    }
}

pub fn stop_offline_native() {
    #[cfg(not(windows))]
    {
        let _ = Command::new("pkill").args(["-x", "aplay"]).status();
        let _ = Command::new("spd-say").arg("-C").status();
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let _ = Command::new("taskkill")
            .args(["/FI", "IMAGENAME eq powershell.exe", "/FI", "WINDOWTITLE eq *SpeechSynthesizer*"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
}

pub fn list_system_voices() -> Vec<VoiceDeviceInfo> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let output = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).GetInstalledVoices() | ForEach-Object { $_.VoiceInfo.Name }",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        if let Ok(out) = output {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let list: Vec<VoiceDeviceInfo> = stdout
                .lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .enumerate()
                .map(|(i, name)| VoiceDeviceInfo {
                    id: name.to_string(),
                    name: name.to_string(),
                    is_default: i == 0,
                })
                .collect();
            if !list.is_empty() {
                return list;
            }
        }
    }
    #[cfg(all(not(windows), target_os = "linux"))]
    {
        return vec![
            VoiceDeviceInfo {
                id: "en".into(),
                name: "English (espeak-ng)".into(),
                is_default: true,
            },
            VoiceDeviceInfo {
                id: "en-us".into(),
                name: "English US (espeak-ng)".into(),
                is_default: false,
            },
            VoiceDeviceInfo {
                id: "en-gb".into(),
                name: "English UK (espeak-ng)".into(),
                is_default: false,
            },
        ];
    }
    #[cfg(not(target_os = "linux"))]
    vec![VoiceDeviceInfo {
        id: "default".into(),
        name: "System Default Voice".into(),
        is_default: true,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesizes_valid_wav_bytes() {
        let wav = synthesize_speech_wav_bytes("Hello SKYDESK", "en", 1.0)
            .expect("TTS WAV synthesis should succeed");
        assert!(wav.len() > 1000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
    }
}
