use futures::{StreamExt, stream};
use kitabolo::{
    intent::{Act, Intent, Screen, understand},
    sarvam::Sarvam,
};
use serde_json::Value;
use std::{collections::HashMap, time::Duration};
use tokio::{sync::Mutex, time::sleep};

const APART: Duration = Duration::from_millis(550);

async fn calm(sarvam: &Sarvam, said: &str, screen: &Screen) -> anyhow::Result<Intent> {
    static TURN: Mutex<()> = Mutex::const_new(());
    let turn = TURN.lock().await;
    sleep(APART).await;
    drop(turn);
    understand(sarvam, &format!("{said}।"), screen).await
}

async fn score(file: &str, needed: f32) {
    let data: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let screens: HashMap<String, Screen> = serde_json::from_value(data["screens"].clone()).unwrap();
    let phrases = data["phrases"].as_array().unwrap();
    let sarvam = Sarvam::new().unwrap();
    let results: Vec<(bool, f32, String)> = stream::iter(phrases)
        .map(|p| {
            let (sarvam, screen) = (&sarvam, &screens[p["screen"].as_str().unwrap()]);
            async move {
                let said = p["say"].as_str().unwrap();
                let got = calm(sarvam, said, screen).await.unwrap();
                let right = p["want"]
                    .as_str()
                    .unwrap()
                    .split(' ')
                    .any(|w| w == got.kind)
                    && p["item"].as_u64().is_none_or(|n| n == got.item as u64)
                    && p["number"]
                        .as_u64()
                        .is_none_or(|n| Some(n as u32) == got.number)
                    && p["language"]
                        .as_str()
                        .is_none_or(|l| Some(l) == got.language.as_deref());
                (
                    right,
                    got.sure,
                    format!("{said} | want {} | got {got:?}", p["want"]),
                )
            }
        })
        .buffered(4)
        .collect()
        .await;
    for (right, sure, line) in &results {
        if !right || *sure < 0.6 {
            println!(
                "{} {sure:.2} {line}",
                if *right { "ok   " } else { "WRONG" }
            );
        }
    }
    let right = results.iter().filter(|r| r.0).count();
    println!("{right} of {} right", results.len());
    assert!(right as f32 >= needed * results.len() as f32);
}

#[tokio::test]
#[ignore = "calls Sarvam"]
async fn understands_known_phrases() {
    score("tests/phrases.json", 0.95).await;
}

#[tokio::test]
#[ignore = "calls Sarvam"]
async fn understands_phrases_nobody_tuned_for() {
    score("tests/fresh_phrases.json", 0.9).await;
}

#[tokio::test]
#[ignore = "calls Sarvam"]
async fn leaves_family_talk_alone() {
    let data: Value =
        serde_json::from_str(&std::fs::read_to_string("tests/room_talk.json").unwrap()).unwrap();
    let screens: HashMap<String, Screen> = serde_json::from_value(data["screens"].clone()).unwrap();
    let sarvam = Sarvam::new().unwrap();
    let results: Vec<(bool, Act, String)> = stream::iter(data["phrases"].as_array().unwrap())
        .map(|p| {
            let (sarvam, screen) = (&sarvam, &screens[p["screen"].as_str().unwrap()]);
            async move {
                let said = p["say"].as_str().unwrap();
                let got = calm(sarvam, said, screen).await.unwrap();
                let act = got.act(screen.open.is_some());
                let talk = p["talk"] == true;
                let right = if talk {
                    act != Act::Do
                } else {
                    act == Act::Do
                        && p["want"]
                            .as_str()
                            .unwrap()
                            .split(' ')
                            .any(|w| w == got.kind)
                };
                let line = format!(
                    "{} {said} | {act:?} {} {:.2} meant {:.2} | want {}",
                    p["set"], got.kind, got.sure, got.meant, p["want"]
                );
                (right, act, line)
            }
        })
        .buffered(4)
        .collect()
        .await;
    for (right, _, line) in &results {
        println!("{} {line}", if *right { "ok   " } else { "WRONG" });
    }
    let right = results.iter().filter(|r| r.0).count();
    println!("{right} of {} right", results.len());
    assert!(right as f32 >= 0.93 * results.len() as f32);
}
