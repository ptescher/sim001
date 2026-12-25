//! `--bench-draw`: what a draw of the window costs the app's main thread, on a game that nobody
//! plays (no server, no SITL, no 3D view), in a window that is never shown.
//!
//! The battlefield's pictures come from a thread that answers each request at once with a flat
//! picture of the size asked for, so the draws take them off the link and upload them as in a game.
//! Two cases: the camera still, and the camera panning (each draw a new camera and, as they come,
//! new pictures). It draws and does not present, so it says nothing of the GPU or the display.

use crate::cameras::Cameras;
use crate::seat::{Seat, State, Status};
use crate::ui::CommanderView;
use gpui::{
    App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowHandle, WindowOptions, px, size,
};
use recreation_towers::seat::Join;
use recreation_towers::{Game, Rules, Team};
use std::io::Read;
use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};
use teleoperation_battlefield::Battlefield;
use teleoperation_shared::battlefield::{self, Frame, Request, write_frame};

/// The draws of a case that are not counted (the glyphs and the first pictures), and those that are.
const WARM_UP: usize = 60;
const DRAWS: usize = 600;
/// Between two draws: the window draws 60 times a second.
const BEAT: Duration = Duration::from_micros(16_667);

/// A seat in a game a minute in, which no server plays.
fn seat(team: Team) -> Arc<Seat> {
    let rules = Rules::default();
    let mut game = Game::new(rules);
    for _ in 0..600 {
        game.step(0.1);
    }
    // Nothing listens at port 1: the seat stays as it is set here.
    let seat = Seat::connect("127.0.0.1:1", Join::Watch(team));
    let mut s = seat.state();
    s.rules = Some(rules);
    s.view = Some(game.view(team));
    drop(s);
    seat
}

/// What the server sends four times a second: the clock runs, the scores rise and the drones fly.
fn news(seat: &mut State, draw: usize) {
    let Some(v) = seat.view.as_mut().filter(|_| draw.is_multiple_of(15)) else { return };
    v.time += 0.25;
    v.time_left -= 0.25;
    v.score[0] += 0.5;
    for d in &mut v.drones {
        d.alt = 40.0 + (draw / 15 % 20) as f32;
        d.vel = glam::Vec2::new(12.0 + (draw / 15 % 5) as f32, 0.0);
    }
}

/// A 3D view that answers every request with a grey picture; the port of its first camera.
fn view() -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let first = listener.local_addr()?.port() - battlefield::port(0, 0);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = [0; Request::SIZE];
            let mut frame = 0;
            while stream.read_exact(&mut request).is_ok() {
                let Some(r) = Request::decode(&request) else { break };
                frame += 1;
                let stride = r.width as u32 * 4;
                let f = Frame { width: r.width, height: r.height, stride, frame, seq: r.seq, eye: r.eye };
                let picture = [0x60, 0x60, 0x60, 0xff].repeat(r.width as usize * r.height as usize);
                if write_frame(&mut stream, &f, &picture).is_err() {
                    break;
                }
            }
        }
    });
    Ok(first)
}

/// Opens the window, hidden, and draws it; returns when both cases have been drawn.
pub fn run(app: Application) -> std::io::Result<()> {
    let battlefield = Battlefield::connect("127.0.0.1", view()?, 0);
    let seat = seat(Team::Blue);
    app.run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1400.0), px(900.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { appears_transparent: true, ..Default::default() }),
            focus: false,
            show: false,
            ..Default::default()
        };
        let opening = cx.open_window(options, |window, cx| {
            cx.new(|cx| CommanderView::new(seat, Cameras::none(), battlefield, None, window, cx))
        });
        cx.spawn(async move |cx| {
            let window = opening.await.expect("open the window");
            cx.update(|cx| draw(cx, window));
        })
        .detach();
    });
    Ok(())
}

/// Draws the window for both cases, prints what each cost, and quits the app.
fn draw(cx: &mut App, window: WindowHandle<CommanderView>) {
    cx.spawn(async move |cx| {
        for (case, pan) in [("the camera still", false), ("the camera panning", true)] {
            let mut ms = Vec::with_capacity(DRAWS);
            for i in 0..WARM_UP + DRAWS {
                let began = Instant::now();
                let took = window.update(cx, |v, _, cx| {
                    news(&mut v.seat.state(), i);
                    v.seat.state().status = Status::Seated(v.seat.join());
                    v.select(Some(0));
                    if pan {
                        // To and fro, so that it stays on the field.
                        let to = ((i as f32 * 0.02).sin() * 150.0, (i as f32 * 0.013).cos() * 150.0);
                        v.rig.look_at(to.into());
                    }
                    cx.notify();
                });
                let took = took.and_then(|()| {
                    cx.update_window(window.into(), |_, window, cx| {
                        let began = Instant::now();
                        window.draw(cx).clear(cx);
                        began.elapsed()
                    })
                });
                let Ok(took) = took else { return };
                if i >= WARM_UP {
                    ms.push(took.as_secs_f32() * 1000.0);
                }
                let left = BEAT.saturating_sub(began.elapsed());
                cx.background_executor().timer(left).await;
            }
            ms.sort_by(f32::total_cmp);
            println!(
                "bench: {case}: a draw takes {:.2} ms (median), {:.2} ms (90 %), {:.2} ms (99 %)",
                ms[DRAWS / 2],
                ms[DRAWS * 9 / 10],
                ms[DRAWS * 99 / 100]
            );
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}
