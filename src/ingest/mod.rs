// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reading inputs: ROBIN sample output (`robin`) and file helpers (`fsutil`).
//!
//! Every file is read whole, checked to be unchanged while it was read, and hashed, so the
//! snapshot records exactly which bytes it was built from.

pub mod fsutil;
pub mod robin;
