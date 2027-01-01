//! Moves one window to every place and back again, and says what the system has made of it:
//! `cargo run -p nimb-shell --example places -- "part of its title"`. It waits ten seconds for a
//! window with this title to be in front, touches no other one, and ends when another one comes to
//! the front. It needs the permission that NimbTray needs.

slint::slint! {
    #[edition = "1.19"]

    export component Nobody inherits Window {
        width: 2px;
        height: 2px;
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use slint::{ComponentHandle, Timer, TimerMode};

    let title = std::env::args().nth(1).filter(|title| !title.trim().is_empty());
    let title = title.ok_or("say a part of the title of your window")?;
    if !nimb_shell::keys_allowed() {
        return Err("the system does not let this program move windows".into());
    }
    nimb_shell::install(None)?;
    let nobody = Nobody::new()?;
    let (timer, failed) = (Timer::default(), Rc::new(Cell::new(0)));
    timer.start(TimerMode::Repeated, Duration::from_millis(400), {
        let (nobody, failed) = (nobody.clone_strong(), failed.clone());
        let mut trial = trial::Trial::new(title);
        move || {
            if let Some(count) = trial.step(nobody.window()) {
                failed.set(count);
                let _ = slint::quit_event_loop();
            }
        }
    });
    slint::run_event_loop_until_quit()?;
    if failed.get() > 0 { Err(format!("{} did not work", failed.get()).into()) } else { Ok(()) }
}

mod trial {
    use nimb_core::tiling::{Extent, Goal, Layouts, Memory, Own, Place, Stood};
    use nimb_shell::FrontWindow;

    /// Steps until somebody has brought the window to the front.
    const PATIENCE: u32 = 25;

    pub struct Trial {
        title: String,
        looks: u32,
        /// Where it was a moment ago, on its way out of full screen.
        leaving: Option<Stood>,
        begin: Option<(FrontWindow, Stood)>,
        memory: Memory<FrontWindow>,
        choices: Layouts,
        left: Vec<Place>,
        failed: u32,
    }

    impl Trial {
        pub fn new(title: String) -> Self {
            let mut choices = Layouts { gap: 8, edges: true, ..Layouts::default() };
            let own = Own {
                id: 0,
                name: "trial".into(),
                width: Extent::Points(900),
                height: Extent::Percent(70),
                corner: nimb_core::tiling::Corner::ALL[5],
            };
            let own = choices.save_own(own, None).map(Place::Own);
            // Three times the same keys, and back again in the end.
            let again = [Place::LeftHalf; 3];
            let mut left: Vec<_> = Place::TILES.into_iter().chain(again).chain(own).collect();
            left.extend([Place::NextDisplay, Place::Before]);
            left.reverse();
            Self {
                title,
                looks: 0,
                leaving: None,
                begin: None,
                memory: Memory::default(),
                choices,
                left,
                failed: 0,
            }
        }

        /// Returns how many places did not work, once it is over.
        pub fn step(&mut self, nobody: &slint::Window) -> Option<u32> {
            let front = FrontWindow::find().filter(|window| window.title().contains(&self.title));
            let Some((window, now)) = front.and_then(|it| Some((it.clone(), it.stood()?))) else {
                self.looks += 1;
                // Never another window than the one that was named.
                if self.begin.is_some() || self.looks > PATIENCE {
                    println!("no window with \"{}\" is in front", self.title);
                    return Some(self.failed + 1);
                }
                return None;
            };
            // The system moves it for a moment after it is out.
            if window.is_full_screen() || self.leaving.is_some_and(|last| last != now) {
                if self.leaving.is_none() {
                    println!("it leaves full screen: {}", window.leave_full_screen());
                }
                self.leaving = Some(now);
                self.looks += 1;
                return (self.looks > PATIENCE).then(|| self.failed + 1);
            }
            let begin = self.begin.get_or_insert_with(|| {
                println!("{:?} of {:?}", window.title(), window.program());
                println!("it stands at {now:?}");
                (window.clone(), now)
            });
            if begin.0 != window {
                println!("another window is in front");
                return Some(self.failed + 1);
            }
            let screens = nimb_shell::tiling_screens(nobody, self.choices.keep_strip);
            let Some(place) = self.left.pop() else {
                let back = begin.1;
                let real = window.put_back(&back);
                println!("back at the begin: {real:?}");
                let is_back = real.is_ok_and(|real| real == back.frame);
                return Some(self.failed + u32::from(!is_back));
            };
            let plan = self.memory.plan(&window, now, place, true, &screens, &self.choices);
            let plan = match plan {
                Ok(plan) => plan,
                Err(refusal) => {
                    println!("{place}: {refusal:?}, {} displays", screens.len());
                    return None;
                }
            };
            let (wanted, real) = match plan.goal {
                Goal::Put(target) => (target.frame, window.put(&target)),
                Goal::Back(stood) => (stood.frame, window.put_back(&stood)),
                Goal::Stay => {
                    println!("{place}: stays");
                    return None;
                }
            };
            match real {
                Ok(real) => {
                    let note = match plan.goal {
                        _ if real == wanted => "as wanted",
                        Goal::Put(target) if target.keeps_size(real) => "keeps a size of its own",
                        _ => "nearly",
                    };
                    println!("{place}: {note}, wanted {wanted:?}, is {real:?}");
                    self.memory.keep(window, now, &plan, real);
                }
                Err(stuck) => {
                    println!("{place}: {stuck:?}, wanted {wanted:?}");
                    self.failed += 1;
                }
            }
            None
        }
    }
}
