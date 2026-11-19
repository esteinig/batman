// SPDX-License-Identifier: AGPL-3.0-or-later
//! Who is running batman (decision D3): the operating system account, which the hospital's
//! sign-on controls, looked up in the roster of `lab.toml`. batman holds no passwords and reads
//! the account from the operating system, never from an environment variable or an argument.

use crate::error::{Error, Result};
use crate::model::lab::{Lab, Staff};

/// What a roster entry must allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    /// Named as the reporter in `review.toml`.
    Report,
    /// Running `authorise` or `amend`.
    Authorise,
    /// Running `authorise` or `amend` on a final report (a consultant).
    AuthoriseFinal,
}

/// The account name of the user running this process.
///
/// # Errors
///
/// [`Error::NotAuthorised`] if the operating system does not give one.
///
/// Implements: SRS-AUD-003
pub fn current_account() -> Result<String> {
    whoami::fallible::username().map_err(|e| Error::NotAuthorised {
        message: format!("cannot read the operating system account: {e}"),
    })
}

/// The roster entry of `account`, if it has `permission`.
///
/// # Errors
///
/// [`Error::NotAuthorised`] if `account` is not on the roster or lacks the permission.
///
/// Implements: SRS-AUD-003, SRS-AUD-009
pub fn require<'a>(lab: &'a Lab, account: &str, permission: Permission) -> Result<&'a Staff> {
    let staff = lab
        .staff_member(account)
        .ok_or_else(|| Error::NotAuthorised {
            message: format!("account {account:?} is not on the roster ([[staff]] in lab.toml)"),
        })?;
    let (allowed, what, set) = match permission {
        Permission::Report => (staff.report, "report", "report = true"),
        Permission::Authorise => (staff.authorise, "authorise", "authorise = true"),
        Permission::AuthoriseFinal => (
            staff.authorise && staff.authorise_final,
            "authorise a final report",
            "authorise = true and authorise_final = true",
        ),
    };
    if allowed {
        Ok(staff)
    } else {
        Err(Error::NotAuthorised {
            message: format!(
                "account {account:?} may not {what} (set {set} in its [[staff]] entry)"
            ),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::{Permission, current_account, require};
    use crate::model::lab::{Lab, Staff};

    fn lab() -> Lab {
        let mut lab: Lab = toml::from_str(
            r#"
name = "Lab"
jurisdiction = "AU"
time_zone = "Australia/Sydney"
report_id_prefix = "TST"
"#,
        )
        .unwrap();
        lab.staff = vec![
            Staff {
                account: "path1".into(),
                name: "Dr P One".into(),
                role: "Neuropathologist".into(),
                registration: "MED0000000001".into(),
                report: true,
                authorise: true,
                authorise_final: false,
            },
            Staff {
                account: "cons1".into(),
                name: "Dr C One".into(),
                role: "Consultant neuropathologist".into(),
                registration: "MED0000000002".into(),
                report: true,
                authorise: true,
                authorise_final: true,
            },
            Staff {
                account: "reg1".into(),
                name: "Dr R One".into(),
                role: "Registrar".into(),
                registration: String::new(),
                report: true,
                authorise: false,
                authorise_final: true,
            },
        ];
        lab
    }

    /// Verifies: SRS-AUD-003, SRS-AUD-009
    #[test]
    fn only_rostered_accounts_with_the_permission_pass() {
        let lab = lab();
        assert_eq!(
            require(&lab, "path1", Permission::Authorise).unwrap().name,
            "Dr P One"
        );
        assert!(require(&lab, "reg1", Permission::Report).is_ok());
        let err = require(&lab, "reg1", Permission::Authorise).unwrap_err();
        assert_eq!(err.exit_code(), 4);
        assert!(err.to_string().contains("may not authorise"));
        let err = require(&lab, "someone", Permission::Report).unwrap_err();
        assert!(err.to_string().contains("not on the roster"));
        // Account names match exactly.
        assert!(require(&lab, "PATH1", Permission::Report).is_err());
        // Final reports need a consultant: authorise_final on top of authorise.
        assert!(require(&lab, "cons1", Permission::AuthoriseFinal).is_ok());
        let err = require(&lab, "path1", Permission::AuthoriseFinal).unwrap_err();
        assert!(err.to_string().contains("authorise a final report"));
        assert!(require(&lab, "reg1", Permission::AuthoriseFinal).is_err());
        assert!(!current_account().unwrap().is_empty());
    }
}
