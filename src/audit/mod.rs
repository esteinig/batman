// SPDX-License-Identifier: AGPL-3.0-or-later
//! Report lifecycle and audit (plan §9): the pathologist's review, authorisation by a person on
//! the laboratory's roster, amendment, the append-only report store and its verification.
//!
//! | Module | Role |
//! |---|---|
//! | [`identity`] | The operating system account running batman, and the roster check |
//! | [`review`] | Checks `review.toml` against the proposal and the roster |
//! | [`store`] | Write-once report store: IDs, versions, files, never deletes |
//! | [`manifest`] | Manifest and supersession records of a stored version |
//! | [`lifecycle`] | `authorise`, `amend` and `verify` |

pub mod identity;
pub mod lifecycle;
pub mod manifest;
pub mod review;
pub mod store;
