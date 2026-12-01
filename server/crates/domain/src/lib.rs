//! Core domain state machines and authorization invariants for `adehone-admin`.
//!
//! Only the `account` module mutates [`UserStatus`].

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Account approval lifecycle (`docs/user-approval.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UserStatus {
    Pending,
    Active,
    Rejected,
    Revoked,
    Deleted,
}

impl UserStatus {
    /// Returns true iff transitioning from `self` to `target` is valid.
    pub fn can_transition_to(self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::Pending, Self::Active | Self::Rejected | Self::Deleted)
                | (Self::Rejected, Self::Pending | Self::Deleted)
                | (Self::Active, Self::Revoked | Self::Deleted)
                | (Self::Revoked, Self::Active | Self::Deleted)
        )
    }

    pub fn can_use_api(self) -> bool {
        matches!(self, Self::Active)
    }
}

/// Administrative RBAC roles (`docs/user-approval.md` §9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AdminRole {
    SystemAdmin,
    UserAdmin,
    SkillAdmin,
    Auditor,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DomainError {
    #[error("invalid status transition from {from:?} to {to:?}")]
    InvalidStatusTransition { from: UserStatus, to: UserStatus },
    #[error("optimistic lock conflict")]
    VersionConflict,
    #[error("cannot perform this action on your own account")]
    SelfActionForbidden,
    #[error("user admin cannot modify an account that holds an admin role")]
    PrivilegeEscalationForbidden,
    #[error("cannot remove, revoke, or delete the last system admin")]
    LastSystemAdminProtected,
    #[error("insufficient admin role")]
    ForbiddenRole,
}

/// Enforces `docs/user-approval.md` §3 state transitions.
pub fn validate_status_transition(from: UserStatus, to: UserStatus) -> Result<(), DomainError> {
    if !from.can_transition_to(to) {
        return Err(DomainError::InvalidStatusTransition { from, to });
    }
    Ok(())
}

/// Enforces `docs/user-approval.md` §9 admin safety guards:
/// - No self-approval, self-revocation, self-deletion, or self-role-change
/// - `UserAdmin` cannot modify accounts holding any admin role
/// - Last `SystemAdmin` cannot be revoked, deleted, or stripped of `SystemAdmin`
pub fn check_admin_target_mutation(
    actor_id: &str,
    actor_roles: &HashSet<AdminRole>,
    target_id: &str,
    target_roles: &HashSet<AdminRole>,
    removes_system_admin_capability: bool,
    remaining_active_system_admins_excluding_target: usize,
) -> Result<(), DomainError> {
    if actor_id == target_id {
        return Err(DomainError::SelfActionForbidden);
    }

    let actor_is_system_admin = actor_roles.contains(&AdminRole::SystemAdmin);
    let actor_is_user_admin = actor_roles.contains(&AdminRole::UserAdmin);
    if !actor_is_system_admin && !actor_is_user_admin {
        return Err(DomainError::ForbiddenRole);
    }

    if !actor_is_system_admin && !target_roles.is_empty() {
        return Err(DomainError::PrivilegeEscalationForbidden);
    }

    if removes_system_admin_capability
        && target_roles.contains(&AdminRole::SystemAdmin)
        && remaining_active_system_admins_excluding_target == 0
    {
        return Err(DomainError::LastSystemAdminProtected);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_status_transition_matrix() {
        assert!(validate_status_transition(UserStatus::Pending, UserStatus::Active).is_ok());
        assert!(validate_status_transition(UserStatus::Pending, UserStatus::Rejected).is_ok());
        assert!(validate_status_transition(UserStatus::Rejected, UserStatus::Pending).is_ok());
        assert!(validate_status_transition(UserStatus::Active, UserStatus::Revoked).is_ok());
        assert!(validate_status_transition(UserStatus::Revoked, UserStatus::Active).is_ok());
        assert!(validate_status_transition(UserStatus::Revoked, UserStatus::Deleted).is_ok());

        // Illegal transitions
        assert!(validate_status_transition(UserStatus::Pending, UserStatus::Revoked).is_err());
        assert!(validate_status_transition(UserStatus::Rejected, UserStatus::Active).is_err());
        assert!(validate_status_transition(UserStatus::Deleted, UserStatus::Active).is_err());
        assert!(validate_status_transition(UserStatus::Deleted, UserStatus::Pending).is_err());
    }

    #[test]
    fn admin_safety_guards_prevent_self_escalation_and_last_sysadmin_removal() {
        let sys = HashSet::from([AdminRole::SystemAdmin]);
        let user_admin = HashSet::from([AdminRole::UserAdmin]);
        let skill_admin = HashSet::from([AdminRole::SkillAdmin]);
        let empty = HashSet::new();

        // Self action forbidden
        assert_eq!(
            check_admin_target_mutation("u1", &sys, "u1", &sys, true, 2),
            Err(DomainError::SelfActionForbidden)
        );
        // UserAdmin cannot modify SkillAdmin
        assert_eq!(
            check_admin_target_mutation("u1", &user_admin, "u2", &skill_admin, false, 1),
            Err(DomainError::PrivilegeEscalationForbidden)
        );
        // UserAdmin can modify regular user
        assert!(check_admin_target_mutation("u1", &user_admin, "u2", &empty, false, 1).is_ok());
        // Last SystemAdmin protected
        assert_eq!(
            check_admin_target_mutation("u1", &sys, "u2", &sys, true, 0),
            Err(DomainError::LastSystemAdminProtected)
        );
        // Removing SystemAdmin succeeds when another remains
        assert!(check_admin_target_mutation("u1", &sys, "u2", &sys, true, 1).is_ok());
    }
}
