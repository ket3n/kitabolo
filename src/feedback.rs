use crate::intent::Screen;
use serde_json::{Value, json};

/// Steps that open something else, after which the old page and title mean nothing.
const MOVING: [&str; 10] = [
    "open", "pick", "find", "home", "library", "close", "done", "goback", "searches", "add",
];

pub fn moves(step: &Value) -> bool {
    step["do"].as_str().is_some_and(|s| MOVING.contains(&s))
}

/// The lowest and highest value of what the reader can set.
fn range(name: &str, of: f64) -> (f64, f64) {
    match name {
        "speed" => (0.7, 1.3),
        "volume" => (10.0, 100.0),
        "letters" => (-3.0, 6.0),
        _ if of < 1.0 => (1.0, f64::MAX),
        _ => (1.0, of),
    }
}

/// The value a step asks for, and the nearest one that is allowed.
pub fn within(name: &str, step: &Value, before: f64, of: f64) -> (f64, f64) {
    let asked = if let Some(by) = step["by"].as_f64() {
        before + by
    } else if let Some(part) = step["part"].as_f64() {
        (of * part / 100.0).round()
    } else if let Some(last) = step["last"].as_f64() {
        of - last
    } else {
        step["to"].as_f64().unwrap_or(before)
    };
    let asked = (asked * 10.0).round() / 10.0;
    let (low, high) = range(name, of);
    (asked, asked.clamp(low, high))
}

/// What the steps change on the reader's screen, so that any page can show it, and how to take it back.
///
/// `did` has one entry for each step, with `from` and `to` where the step sets a value. `limit` is
/// true when the value could not move as far as was asked. `undo` holds the steps that put the old
/// values back, or null when only the page itself can go back, such as after opening another book.
pub fn feedback(steps: &[Value], screen: &Screen) -> Value {
    let mut now = json!({
        "page": screen.now.page, "speed": screen.now.speed, "volume": screen.now.volume,
        "letters": screen.now.letters, "language": screen.now.language,
        "lights": screen.now.lights, "night": screen.now.night, "paper": screen.now.paper,
    });
    let of = f64::from(screen.now.of);
    let mut undo = Some(Vec::new());
    let mut moved = false;
    let did: Vec<Value> = steps
        .iter()
        .map(|step| {
            let name = step["do"].as_str().unwrap_or_default();
            let old = now[name].clone();
            match name {
                "page" | "speed" | "volume" | "letters" => {}
                "language" | "lights" | "night" | "paper" => {
                    let new = step["to"].clone();
                    // A colour for the day also ends the night, so taking it back brings the night again.
                    if name == "paper" && now["night"] == true {
                        now["night"] = false.into();
                        if let Some(undo) = &mut undo {
                            undo.push(json!({"do": "night", "to": true}));
                        }
                    }
                    if let Some(undo) = &mut undo
                        && new != old
                    {
                        undo.push(json!({"do": name, "to": old}));
                    }
                    now[name] = new.clone();
                    return json!({"do": name, "from": old, "to": new});
                }
                _ => {
                    moved |= moves(step) || ["chapter", "story"].contains(&name);
                    if !["read", "again", "stop", "help", "explain", "define"].contains(&name) {
                        undo = None;
                    }
                    return step.clone();
                }
            }
            if name == "page" && moved {
                undo = None;
                return step.clone();
            }
            let leaf = step["by"].as_f64().filter(|by| by.abs() == 1.0);
            // Only the page knows how much text one leaf holds, so its new place is left for it to tell.
            if let Some(by) = leaf.filter(|_| name == "page" && screen.now.held && of >= 1.0) {
                moved = true;
                if let Some(undo) = &mut undo {
                    undo.push(json!({"do": name, "by": -by}));
                }
                return json!({"do": name, "by": by, "unit": "leaf"});
            }
            if name == "page" && of < 1.0 {
                return json!({"do": name, "limit": true});
            }
            let before = old.as_f64().unwrap_or_default();
            let (asked, after) = within(name, step, before, of);
            if let Some(undo) = &mut undo
                && after != before
            {
                undo.push(json!({"do": name, "to": before}));
            }
            now[name] = after.into();
            let mut done =
                json!({"do": name, "from": before, "to": after, "limit": asked != after});
            if name == "page" {
                done["of"] = of.into();
            }
            done
        })
        .collect();
    if let Some(undo) = &mut undo {
        undo.reverse();
    }
    json!({"did": did, "undo": undo.filter(|u| !u.is_empty())})
}

/// The steps with every setting inside its range. Page moves stay as they were asked, because only the
/// page knows how to turn a leaf and to say that the book ends there.
pub fn allowed(steps: &[Value], told: &Value) -> Vec<Value> {
    let keep = |(step, did): (&Value, &Value)| {
        if did["limit"] == true && did["to"].is_number() && step["do"] != "page" {
            json!({"do": step["do"], "to": did["to"]})
        } else {
            step.clone()
        }
    };
    let did = told["did"].as_array().map(Vec::as_slice);
    steps
        .iter()
        .zip(did.unwrap_or_default())
        .map(keep)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_only_values_that_are_allowed() {
        let steps = [
            json!({"do": "speed", "to": 9}),
            json!({"do": "volume", "by": 25}),
            json!({"do": "letters", "by": 1}),
            json!({"do": "page", "to": 900}),
            json!({"do": "open", "text": "Kim"}),
            json!({"do": "page", "to": 900}),
        ];
        let told = feedback(&steps, &screen());
        assert_eq!(
            Value::from(allowed(&steps, &told)),
            json!([
                {"do": "speed", "to": 1.3}, {"do": "volume", "to": 100.0}, {"do": "letters", "by": 1},
                {"do": "page", "to": 900}, {"do": "open", "text": "Kim"}, {"do": "page", "to": 900}
            ])
        );
        assert_eq!(told["did"][5], steps[5]);
        let faster = [json!({"do": "speed", "by": 0.1})];
        let unsaid = Screen::default();
        assert_eq!(allowed(&faster, &feedback(&faster, &unsaid)), faster);
    }

    fn screen() -> Screen {
        serde_json::from_value(json!({"now": {
            "page": 27, "of": 55, "speed": 1.0, "volume": 100, "letters": 0, "language": "hi-IN", "lights": true,
        }}))
        .unwrap()
    }

    #[test]
    fn says_what_changed_and_how_to_undo_it() {
        let steps = [
            json!({"do": "page", "by": 2}),
            json!({"do": "letters", "by": 1}),
            json!({"do": "language", "to": "ta-IN"}),
        ];
        let told = feedback(&steps, &screen());
        assert_eq!(
            told["did"][0],
            json!({"do": "page", "from": 27.0, "to": 29.0, "of": 55.0, "limit": false})
        );
        assert_eq!(told["undo"][0], json!({"do": "language", "to": "hi-IN"}));
        assert_eq!(told["undo"][2], json!({"do": "page", "to": 27.0}));
    }

    #[test]
    fn leaves_the_place_after_one_leaf_to_the_page() {
        let mut held = screen();
        held.now.held = true;
        let told = feedback(&[json!({"do": "page", "by": 1})], &held);
        assert_eq!(
            told["did"][0],
            json!({"do": "page", "by": 1.0, "unit": "leaf"})
        );
        assert_eq!(told["undo"], json!([{"do": "page", "by": -1.0}]));
        let two = [
            json!({"do": "page", "by": 1}),
            json!({"do": "page", "to": 9}),
        ];
        assert_eq!(feedback(&two, &held)["undo"], Value::Null);
    }

    #[test]
    fn stops_at_the_ends_and_adds_up() {
        let steps = [
            json!({"do": "page", "last": 0}),
            json!({"do": "page", "by": -5}),
            json!({"do": "volume", "by": 25}),
        ];
        let told = feedback(&steps, &screen());
        assert_eq!(
            (&told["did"][1]["from"], &told["did"][1]["to"]),
            (&json!(55.0), &json!(50.0))
        );
        assert_eq!(told["did"][2]["limit"], true);
        assert_eq!(told["undo"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn taking_back_a_day_colour_brings_the_night_again() {
        let mut screen = Screen::default();
        screen.now.night = true;
        let told = feedback(&[json!({"do": "paper", "to": "old"})], &screen);
        let undo = json!([{"do": "paper", "to": "white"}, {"do": "night", "to": true}]);
        assert_eq!(told["undo"], undo);
    }

    #[test]
    fn opening_a_book_is_undone_by_the_page() {
        let told = feedback(&[json!({"do": "find", "text": "moon"})], &screen());
        assert_eq!(
            (&told["did"][0]["text"], &told["undo"]),
            (&json!("moon"), &Value::Null)
        );
        let closed = feedback(&[json!({"do": "page", "by": 1})], &Screen::default());
        assert_eq!(closed["did"][0]["limit"], true);
    }
}
