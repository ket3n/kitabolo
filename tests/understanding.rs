use futures::{StreamExt, stream};
use kitabolo::{
    agent::{plan, respond},
    desk::language_name,
    import::language_of,
    intent::{Act, Intent, Screen, call, understand},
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
                let act = got.act(screen.open.is_some(), screen.aloud, screen.talk.is_some());
                let right = p["want"]
                    .as_str()
                    .unwrap()
                    .split(' ')
                    .any(|w| w == got.kind || w == "reply" && act == Act::Reply)
                    && p["count"].as_u64().is_none_or(|n| n == got.count as u64)
                    && p["item"].as_u64().is_none_or(|n| n == got.item as u64)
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
        println!(
            "{} {sure:.2} {line}",
            if *right { "ok   " } else { "WRONG" }
        );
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
async fn tells_a_scene_from_a_topic() {
    score("tests/searches.json", 0.95).await;
}

async fn carries_out(set: &str, needed: f32) {
    let data: Value =
        serde_json::from_str(&std::fs::read_to_string("tests/requests.json").unwrap()).unwrap();
    let screens: HashMap<String, Screen> = serde_json::from_value(data["screens"].clone()).unwrap();
    let phrases: Vec<&Value> = data["phrases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["set"] == set)
        .collect();
    let sarvam = Sarvam::new().unwrap();
    let results: Vec<(bool, String)> = stream::iter(&phrases)
        .map(|p| {
            let (sarvam, screen) = (&sarvam, &screens[p["screen"].as_str().unwrap()]);
            async move {
                let said = p["say"].as_str().unwrap();
                let mut screen = screen.clone();
                if let Some(before) = p["before"].as_str() {
                    screen.recent = before.split('|').map(str::to_owned).collect();
                    screen.talk = before.contains("Kitabolo:").then(|| before.to_owned());
                }
                let got = calm(sarvam, said, &screen).await.unwrap();
                let act = got.act(screen.open.is_some(), screen.aloud, screen.talk.is_some());
                let did = if act == Act::Ignore || act == Act::Check {
                    format!("{act:?} {}", got.kind)
                } else {
                    let spoken = language_name(language_of(said)).unwrap();
                    let planned = plan(sarvam, said, &screen, spoken);
                    let plan = respond(&got, false, said, &screen, planned).await.unwrap();
                    if let Some(step) = plan.unasked(&got) {
                        format!("Check {step}")
                    } else if got.searches()
                        && act == Act::Do
                        && (plan.say.is_some() || plan.only_searches(&screen, &got.kind))
                    {
                        format!("Do {}", got.kind)
                    } else {
                        plan.say.map_or(plan.wrote, |text| format!("say {text}"))
                    }
                };
                let right = p["want"].as_array().unwrap().iter().any(|w| {
                    let want = w.as_str().unwrap();
                    let did = if screen.aloud {
                        did.trim_end_matches("; read")
                    } else {
                        did.as_str()
                    };
                    want.strip_suffix('*')
                        .map_or(did == want, |start| did.starts_with(start))
                });
                (
                    right,
                    format!(
                        "{said} => {did} | {} {:.2} meant {:.2}",
                        got.kind, got.sure, got.meant
                    ),
                )
            }
        })
        .buffered(6)
        .collect()
        .await;
    for (right, line) in &results {
        println!("{} {line}", if *right { "ok   " } else { "WRONG" });
    }
    let right = results.iter().filter(|r| r.0).count();
    println!("{right} of {} right", results.len());
    assert!(right as f32 >= needed * results.len() as f32);
}

#[tokio::test]
#[ignore = "calls Sarvam"]
async fn carries_out_known_requests() {
    carries_out("known", 0.85).await;
}

#[tokio::test]
#[ignore = "calls Sarvam"]
async fn carries_out_requests_in_every_language() {
    carries_out("spoken", 0.85).await;
}

#[tokio::test]
#[ignore = "calls Sarvam"]
async fn moves_around_the_shelf_and_the_results() {
    carries_out("shelf", 0.85).await;
}

#[tokio::test]
#[ignore = "calls Sarvam"]
async fn goes_on_where_the_reader_stopped() {
    carries_out("resume", 0.9).await;
}

#[tokio::test]
#[ignore = "calls Sarvam"]
async fn finds_scenes_in_books_the_reader_has() {
    carries_out("scenes", 0.9).await;
}

#[tokio::test]
#[ignore = "calls Sarvam"]
async fn leaves_the_front_pages_for_the_story() {
    carries_out("opening", 0.9).await;
}

#[tokio::test]
#[ignore = "calls Sarvam"]
async fn never_repeats_what_is_done() {
    carries_out("history", 0.9).await;
}

#[tokio::test]
#[ignore = "calls Sarvam"]
async fn carries_out_requests_nobody_tuned_for() {
    carries_out("fresh", 0.8).await;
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
                let act = got.act(screen.open.is_some(), screen.aloud, screen.talk.is_some());
                let talk = p["talk"] == true;
                let right = if talk {
                    act != Act::Do && act != Act::Reply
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

async fn spoken_to(set: &str, needed: f32) {
    let data: Value =
        serde_json::from_str(&std::fs::read_to_string("tests/spoken_to.json").unwrap()).unwrap();
    let screens: HashMap<String, Screen> = serde_json::from_value(data["screens"].clone()).unwrap();
    let phrases = data["phrases"].as_array().unwrap();
    let phrases: Vec<&Value> = phrases.iter().filter(|p| p["set"] == set).collect();
    let sarvam = Sarvam::new().unwrap();
    let results: Vec<(bool, String)> = stream::iter(&phrases)
        .map(|p| {
            let (sarvam, screen) = (&sarvam, &screens[p["screen"].as_str().unwrap()]);
            async move {
                let said = p["say"].as_str().unwrap();
                let got = calm(sarvam, said, screen).await.unwrap();
                let act = got.act(screen.open.is_some(), screen.aloud, screen.talk.is_some());
                let called = call(said).unwrap_or_default();
                let want = p["want"].as_str().unwrap();
                let right = match want {
                    "ignored" => act == Act::Ignore,
                    "sleep" => called == "sleep" || act == Act::Do && got.kind == "sleep",
                    _ => called.is_empty() && act == Act::Do && want.contains(&got.kind),
                };
                let line = format!(
                    "{want} | {said} | {act:?} {} {:.2} meant {:.2} | {called}",
                    got.kind, got.sure, got.meant
                );
                (right, line)
            }
        })
        .buffered(4)
        .collect()
        .await;
    for (right, line) in &results {
        println!("{} {line}", if *right { "ok   " } else { "WRONG" });
    }
    let right = results.iter().filter(|r| r.0).count();
    println!("{right} of {} right", results.len());
    assert!(right as f32 >= needed * results.len() as f32);
}

#[tokio::test]
#[ignore = "calls Sarvam"]
async fn knows_when_it_is_spoken_to() {
    spoken_to("known", 0.9).await;
}

#[tokio::test]
#[ignore = "calls Sarvam"]
async fn knows_when_it_is_spoken_to_in_words_nobody_tuned_for() {
    spoken_to("unseen", 0.85).await;
}
