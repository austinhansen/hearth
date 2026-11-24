//! The "timer" widget: a countdown timer or Pomodoro focus timer. Runs in the browser.

use crate::widgets::{Opt, Registry, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("timer", "Timer", "timer")
            .describe("A kitchen timer, or focus sessions with breaks (Pomodoro).")
            .size(2, 1)
            .opt(Opt::select(
                "mode",
                "Kind",
                "timer",
                &[("timer", "Timer"), ("pomodoro", "Focus and breaks")],
            ))
            .opt(Opt::number("timerMinutes", "Minutes", 10.0, 1.0, 1440.0))
            .opt(Opt::number(
                "focusMinutes",
                "Focus minutes",
                25.0,
                1.0,
                180.0,
            ))
            .opt(Opt::number(
                "shortBreakMinutes",
                "Short break minutes",
                5.0,
                1.0,
                60.0,
            ))
            .opt(Opt::number(
                "longBreakMinutes",
                "Long break minutes",
                15.0,
                1.0,
                120.0,
            ))
            .opt(Opt::number(
                "sessionsBeforeLongBreak",
                "Sessions before a long break",
                4.0,
                1.0,
                12.0,
            ))
            .opt(Opt::switch(
                "autoStartBreaks",
                "Start breaks automatically",
                false,
            ))
            .opt(Opt::switch(
                "autoStartFocus",
                "Start focus automatically",
                false,
            )),
    );
}
