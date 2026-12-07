//! Convocatoria y préstamos (invariantes 13-15).

use serde::Serialize;

use crate::{Attendance, DomainError, DomainResult, LineupSource, LoanStatus, Millis, Role};

/// Una plaza activa (no retirada) de la convocatoria.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub character_id: i64,
    pub role: Role,
    pub source: LineupSource,
    pub loan_status: Option<LoanStatus>,
}

/// Comprueba que cabe una plaza más. Las plazas de préstamos rechazados no cuentan.
pub fn check_capacity(size: u32, slots: &[Slot]) -> DomainResult<()> {
    if occupied(slots) >= size as usize {
        return Err(DomainError::LineupFull { size });
    }
    Ok(())
}

/// Plazas que ocupan sitio (todo menos los préstamos rechazados).
pub fn occupied(slots: &[Slot]) -> usize {
    slots
        .iter()
        .filter(|s| s.loan_status != Some(LoanStatus::Declined))
        .count()
}

/// Qué tipo de plaza será un pj que entra en la convocatoria.
///
/// - Miembro activo del roster → plaza de miembro.
/// - De fuera → préstamo: el evento necesita instancia y el pj no puede tener lockout.
pub fn classify_entry(
    is_member: bool,
    event_has_instance: bool,
    has_lockout: bool,
) -> DomainResult<LineupSource> {
    if is_member {
        return Ok(LineupSource::Member);
    }
    if !event_has_instance {
        return Err(DomainError::LoanNeedsInstance);
    }
    if has_lockout {
        return Err(DomainError::HasLockout);
    }
    Ok(LineupSource::Loan)
}

/// Responder a un préstamo: solo si está pendiente.
pub fn check_loan_answer(slot: &Slot) -> DomainResult<()> {
    if slot.source != LineupSource::Loan {
        return Err(DomainError::NotALoan);
    }
    if slot.loan_status != Some(LoanStatus::Pending) {
        return Err(DomainError::LoanAlreadyAnswered);
    }
    Ok(())
}

/// La asistencia se marca cuando la raid ya ha empezado.
pub fn check_attendance(
    event_starts_at: Millis,
    now: Millis,
    _value: Attendance,
) -> DomainResult<()> {
    if now < event_starts_at {
        return Err(DomainError::AttendanceTooEarly);
    }
    Ok(())
}

/// Aviso en vivo sobre la convocatoria (no bloquea: ver Q1 en docs/09).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Warning {
    MissingTanks { have: u32, need: u32 },
    MissingHeals { have: u32, need: u32 },
    LoanPending { character_id: i64 },
    LoanDeclined { character_id: i64 },
}

impl Warning {
    pub const fn fluent_key(&self) -> &'static str {
        match self {
            Self::MissingTanks { .. } => "warn-missing-tanks",
            Self::MissingHeals { .. } => "warn-missing-heals",
            Self::LoanPending { .. } => "warn-loan-pending",
            Self::LoanDeclined { .. } => "warn-loan-declined",
        }
    }
}

/// Recuento por rol de las plazas que ocupan sitio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Counts {
    pub tanks: u32,
    pub heals: u32,
    pub dps: u32,
    pub total: u32,
}

pub fn counts(slots: &[Slot]) -> Counts {
    let mut c = Counts::default();
    for s in slots
        .iter()
        .filter(|s| s.loan_status != Some(LoanStatus::Declined))
    {
        match s.role {
            Role::Tank => c.tanks += 1,
            Role::Heal => c.heals += 1,
            Role::Dps => c.dps += 1,
        }
        c.total += 1;
    }
    c
}

/// Avisos de mínimos y préstamos.
pub fn warnings(min_tanks: u32, min_heals: u32, slots: &[Slot]) -> Vec<Warning> {
    let c = counts(slots);
    let mut w = Vec::new();
    if c.tanks < min_tanks {
        w.push(Warning::MissingTanks {
            have: c.tanks,
            need: min_tanks,
        });
    }
    if c.heals < min_heals {
        w.push(Warning::MissingHeals {
            have: c.heals,
            need: min_heals,
        });
    }
    for s in slots {
        match s.loan_status {
            Some(LoanStatus::Pending) => w.push(Warning::LoanPending {
                character_id: s.character_id,
            }),
            Some(LoanStatus::Declined) => w.push(Warning::LoanDeclined {
                character_id: s.character_id,
            }),
            _ => {}
        }
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn slot(id: i64, role: Role, loan: Option<LoanStatus>) -> Slot {
        Slot {
            character_id: id,
            role,
            source: if loan.is_some() {
                LineupSource::Loan
            } else {
                LineupSource::Member
            },
            loan_status: loan,
        }
    }

    #[test]
    fn capacity() {
        let slots: Vec<Slot> = (0..10).map(|i| slot(i, Role::Dps, None)).collect();
        assert_eq!(
            check_capacity(10, &slots),
            Err(DomainError::LineupFull { size: 10 })
        );
        assert_eq!(check_capacity(20, &slots), Ok(()));
        let mut with_declined = slots[..9].to_vec();
        with_declined.push(slot(99, Role::Dps, Some(LoanStatus::Declined)));
        assert_eq!(
            check_capacity(10, &with_declined),
            Ok(()),
            "un préstamo rechazado no ocupa plaza"
        );
    }

    #[test]
    fn loans() {
        assert_eq!(classify_entry(true, false, true), Ok(LineupSource::Member));
        assert_eq!(
            classify_entry(false, false, false),
            Err(DomainError::LoanNeedsInstance)
        );
        assert_eq!(
            classify_entry(false, true, true),
            Err(DomainError::HasLockout)
        );
        assert_eq!(classify_entry(false, true, false), Ok(LineupSource::Loan));
        assert_eq!(
            check_loan_answer(&slot(1, Role::Dps, Some(LoanStatus::Pending))),
            Ok(())
        );
        assert_eq!(
            check_loan_answer(&slot(1, Role::Dps, Some(LoanStatus::Accepted))),
            Err(DomainError::LoanAlreadyAnswered)
        );
        assert_eq!(
            check_loan_answer(&slot(1, Role::Dps, None)),
            Err(DomainError::NotALoan)
        );
    }

    #[test]
    fn attendance_after_start() {
        assert_eq!(
            check_attendance(1000, 999, Attendance::Present),
            Err(DomainError::AttendanceTooEarly)
        );
        assert_eq!(check_attendance(1000, 1000, Attendance::NoShow), Ok(()));
    }

    #[test]
    fn minimum_warnings() {
        let slots = vec![
            slot(1, Role::Tank, None),
            slot(2, Role::Heal, Some(LoanStatus::Pending)),
            slot(3, Role::Heal, Some(LoanStatus::Declined)),
        ];
        let w = warnings(2, 2, &slots);
        assert!(w.contains(&Warning::MissingTanks { have: 1, need: 2 }));
        assert!(w.contains(&Warning::MissingHeals { have: 1, need: 2 }));
        assert!(w.contains(&Warning::LoanPending { character_id: 2 }));
        assert!(w.contains(&Warning::LoanDeclined { character_id: 3 }));
        assert!(
            warnings(1, 1, &slots[..2])
                .iter()
                .all(|w| matches!(w, Warning::LoanPending { .. }))
        );
    }

    proptest! {
        /// Añadiendo solo lo que permite check_capacity, la convocatoria nunca supera el tamaño.
        #[test]
        fn lineup_never_exceeds_size(size in prop::sample::select(vec![10u32, 20, 40]), adds in proptest::collection::vec((0u8..3, any::<bool>(), 0u8..3), 0..80)) {
            let mut slots: Vec<Slot> = Vec::new();
            for (i, (role, loan, loan_state)) in adds.into_iter().enumerate() {
                let role = Role::ALL[role as usize];
                let status = loan.then(|| [LoanStatus::Pending, LoanStatus::Accepted, LoanStatus::Declined][loan_state as usize]);
                if check_capacity(size, &slots).is_ok() {
                    slots.push(slot(i as i64, role, status));
                }
                prop_assert!(occupied(&slots) <= size as usize);
                prop_assert_eq!(counts(&slots).total as usize, occupied(&slots));
            }
        }
    }
}
