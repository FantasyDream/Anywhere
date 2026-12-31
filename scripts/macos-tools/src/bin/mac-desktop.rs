mod desktop;

use std::io::{self, BufRead, Write};

use serde_json::{json, Value};

use desktop::{execute, Request};

fn run_line(line: &str) -> Value {
    let request: Request = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(error) => return json!({"ok": false, "reason": error.to_string()}),
    };
    match execute(&request) {
        Ok(value) => json!({"ok": true, "value": value}),
        Err(error) => json!({"ok": false, "reason": error.message()}),
    }
}

fn main() {
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            break;
        };
        let response = objc2::rc::autoreleasepool(|_| run_line(&line));
        let Ok(mut payload) = serde_json::to_vec(&response) else {
            break;
        };
        payload.push(b'\n');
        if stdout.write_all(&payload).is_err() || stdout.flush().is_err() {
            break;
        }
    }
}
