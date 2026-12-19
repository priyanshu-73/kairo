//! Time the local speech-to-text on a WAV file (16 kHz mono, 16-bit).
//!
//! `cargo run --release -p kairo-audio --example transcribe -- small path/to/ggml-small-q5_1.bin speech.wav [languages] [threads]`
//!
//! Languages: "en", "en,hi" (the likeliest of them) or "auto".

use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, id, model, wav, rest @ ..] = args.as_slice() else {
        eprintln!("usage: transcribe base|small|turbo MODEL.bin speech.wav [languages] [threads]");
        std::process::exit(2);
    };
    let bytes = std::fs::read(wav).expect("read the WAV file");
    let data = bytes
        .windows(4)
        .position(|w| w == b"data")
        .expect("a WAV data chunk")
        + 8;
    let samples: Vec<f32> = bytes[data..]
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
        .collect();
    let t = Instant::now();
    let info = kairo_audio::stt::model(id).expect("model id: base, small or turbo");
    let mut stt = kairo_audio::stt::LocalStt::load(model.as_ref(), info).expect("load the model");
    println!("loaded and warmed up in {} ms", t.elapsed().as_millis());
    let setting = rest.first().map_or("auto", String::as_str);
    let language = kairo_audio::stt::whisper_language(setting);
    let spoken = kairo_audio::stt::whisper_languages(setting);
    if let Some(n) = rest.get(1) {
        stt = stt.with_threads(n.parse().expect("threads: a number"));
    }
    for run in 1..=3 {
        let t = Instant::now();
        let text = stt
            .transcribe_among(&samples, language.as_deref(), &spoken, false)
            .expect("transcribe");
        println!("run {run}: {} ms: {text}", t.elapsed().as_millis());
    }
}
