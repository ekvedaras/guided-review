//! The accent colour a Mac user picks in System Settings. `AppKit` keeps it in the global preference
//! `AppleAccentColor`, which `NSUserDefaults` reads through its cache, so a later read sees a change
//! made since, and no process is started.

use objc2_foundation::{NSNumber, NSUserDefaults, ns_string};

/// -1 graphite, 0 red ... 6 pink; none when the user has not picked one (Multicolor).
pub fn preference() -> Option<i64> {
    let value =
        NSUserDefaults::standardUserDefaults().objectForKey(ns_string!("AppleAccentColor"))?;
    let number = value.downcast_ref::<NSNumber>()?;
    i64::try_from(number.integerValue()).ok()
}
