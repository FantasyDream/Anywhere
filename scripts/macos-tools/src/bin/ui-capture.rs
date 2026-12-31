//! JSON CLI used by scripts/ui-screenshots/capture.py.
#[path = "capture/ax.rs"]
mod ax;
use anywhere_macos_tools::screen;

use anyhow::{bail, ensure, Context, Result};
use objc2::{rc::autoreleasepool, MainThreadMarker};
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSScreen, NSWorkspace};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::*;
use objc2_foundation::NSString;
use serde_json::{json, Value};
use std::{thread::sleep, time::Duration};

fn activate(app: &NSRunningApplication) -> bool {
    !app.isTerminated()
        && app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows)
}

fn click(point: CGPoint, count: i64) -> Result<Value> {
    ensure!(
        CGPreflightPostEventAccess(),
        "mouse event permission denied"
    );
    let source =
        CGEventSource::new(CGEventSourceStateID::HIDSystemState).context("event source")?;
    let event = |kind| {
        CGEvent::new_mouse_event(Some(&source), kind, point, CGMouseButton::Left)
            .context("mouse event")
    };
    let motion = event(CGEventType::MouseMoved)?;
    let down = event(CGEventType::LeftMouseDown)?;
    let up = event(CGEventType::LeftMouseUp)?;
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&motion));
    sleep(Duration::from_millis(30));
    for n in 1..=count.max(1) {
        for e in [&down, &up] {
            CGEvent::set_integer_value_field(Some(e), CGEventField::MouseEventClickState, n);
            CGEvent::post(CGEventTapLocation::HIDEventTap, Some(e));
            sleep(Duration::from_millis(45));
        }
    }
    Ok(json!({"clicked":true}))
}

fn run(args: &[String]) -> Result<Value> {
    let arg = |n: usize| args.get(n).map(String::as_str).context("missing argument");
    let cmd = arg(0)?;
    let number = |n| -> Result<f64> {
        let v = arg(n)?.parse::<f64>()?;
        ensure!(v.is_finite(), "invalid coordinate");
        Ok(v)
    };
    let rect = |i| -> Result<CGRect> {
        Ok(CGRect::new(
            CGPoint::new(number(i)?, number(i + 1)?),
            CGSize::new(number(i + 2)?, number(i + 3)?),
        ))
    };
    let scale = || {
        NSScreen::mainScreen(MainThreadMarker::new().unwrap())
            .map_or(2., |s| s.backingScaleFactor())
    };
    match cmd {
        "list" => screen::list(),
        "cg-list" => Ok(screen::cg_windows()),
        "window" if args.len() == 7 => screen::capture(
            screen::Target::Bounds(arg(1)?.parse()?, rect(2)?, 4.),
            scale(),
            arg(6)?,
        ),
        "window-id" if args.len() == 3 => {
            screen::capture(screen::Target::Id(arg(1)?.parse()?), scale(), arg(2)?)
        }
        "screen" if args.len() == 6 => {
            screen::capture(screen::Target::Region(rect(1)?), scale(), arg(5)?)
        }
        "frontmost" => {
            let app = NSWorkspace::sharedWorkspace().frontmostApplication();
            Ok(
                json!({"pid":app.as_ref().map_or(0,|a|a.processIdentifier()),"bundle_id":app.as_ref().and_then(|a|a.bundleIdentifier()).map(|s|s.to_string()).unwrap_or_default(),"name":app.and_then(|a|a.localizedName()).map(|s|s.to_string()).unwrap_or_default()}),
            )
        }
        "activate-pid" if args.len() == 2 => Ok(
            json!({"activated":NSRunningApplication::runningApplicationWithProcessIdentifier(arg(1)?.parse()?).is_some_and(|a|activate(&a))}),
        ),
        "activate-bundle" | "running-bundle" | "terminate-bundle" if args.len() == 2 => {
            let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(
                &NSString::from_str(arg(1)?),
            );
            let apps: Vec<_> = running.iter().filter(|a| !a.isTerminated()).collect();
            Ok(match cmd {
                "running-bundle" => {
                    json!({"running":!apps.is_empty(),"pids":apps.iter().map(|a|a.processIdentifier()).collect::<Vec<_>>()})
                }
                "terminate-bundle" => {
                    json!({"requested":apps.iter().map(|a|a.terminate()).collect::<Vec<_>>(),"count":apps.len()})
                }
                _ => apps.first().map_or(
                    json!({"activated":false}),
                    |a| json!({"activated":activate(a),"pid":a.processIdentifier()}),
                ),
            })
        }
        "ax-summary" if args.len() == 2 => Ok(ax::summary(arg(1)?.parse()?)),
        "click" => click(
            CGPoint::new(number(1)?, number(2)?),
            args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1),
        ),
        _ => bail!("unknown command or incorrect argument count for {cmd}"),
    }
}

fn main() {
    match autoreleasepool(|_| run(&std::env::args().skip(1).collect::<Vec<_>>())) {
        Ok(value) => println!("{value}"),
        Err(e) => {
            eprintln!("uicapture: {e:#}");
            std::process::exit(1);
        }
    }
}
