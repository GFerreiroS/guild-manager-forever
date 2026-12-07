//! Periodos de reset y lockouts (invariantes 15 y 16).
//!
//! Nada está fijado a un día de la semana: cada instancia tiene su periodo y un instante
//! de reset conocido (`reset_anchor_at`).

use crate::Millis;

const DAY_MS: i64 = 86_400_000;

/// Configuración de reset de una instancia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceReset {
    pub id: i64,
    pub reset_period_days: u32,
    pub reset_anchor_at: Millis,
    pub lockout_group: Option<String>,
}

/// Inicio del periodo que contiene `now`:
/// `anchor + floor((now - anchor) / period) * period`.
pub fn period_start(anchor: Millis, period_days: u32, now: Millis) -> Millis {
    let period = i64::from(period_days.max(1)) * DAY_MS;
    anchor + (now - anchor).div_euclid(period) * period
}

/// Fin (exclusivo) del periodo que contiene `now`.
pub fn period_end(anchor: Millis, period_days: u32, now: Millis) -> Millis {
    period_start(anchor, period_days, now) + i64::from(period_days.max(1)) * DAY_MS
}

/// Instancias que cuentan para el lockout de `target` (ella misma y las de su grupo),
/// con el inicio del periodo actual de cada una.
pub fn lockout_scope(
    target: &InstanceReset,
    all: &[InstanceReset],
    now: Millis,
) -> Vec<(i64, Millis)> {
    let mut scope: Vec<(i64, Millis)> = all
        .iter()
        .filter(|i| {
            i.id == target.id
                || (target.lockout_group.is_some() && i.lockout_group == target.lockout_group)
        })
        .map(|i| {
            (
                i.id,
                period_start(i.reset_anchor_at, i.reset_period_days, now),
            )
        })
        .collect();
    if !scope.iter().any(|(id, _)| *id == target.id) {
        scope.push((
            target.id,
            period_start(target.reset_anchor_at, target.reset_period_days, now),
        ));
    }
    scope
}

/// ¿Hay alguna muerte de boss `(instancia, inicio de periodo)` dentro del ámbito?
pub fn has_lockout(scope: &[(i64, Millis)], kills: &[(i64, Millis)]) -> bool {
    kills.iter().any(|k| scope.contains(k))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    // Miércoles 9 de diciembre de 2026, 04:00 UTC.
    const ANCHOR: Millis = 1_796_788_800_000;

    #[test]
    fn period_math() {
        assert_eq!(period_start(ANCHOR, 7, ANCHOR), ANCHOR);
        assert_eq!(period_start(ANCHOR, 7, ANCHOR + 1), ANCHOR);
        assert_eq!(
            period_start(ANCHOR, 7, ANCHOR + 7 * DAY_MS),
            ANCHOR + 7 * DAY_MS
        );
        assert_eq!(period_start(ANCHOR, 7, ANCHOR - 1), ANCHOR - 7 * DAY_MS);
        assert_eq!(period_end(ANCHOR, 3, ANCHOR + DAY_MS), ANCHOR + 3 * DAY_MS);
    }

    #[test]
    fn lockout_groups() {
        let bd = InstanceReset {
            id: 1,
            reset_period_days: 7,
            reset_anchor_at: ANCHOR,
            lockout_group: Some("t1".into()),
        };
        let hy = InstanceReset {
            id: 2,
            reset_period_days: 7,
            reset_anchor_at: ANCHOR,
            lockout_group: Some("t1".into()),
        };
        let ony = InstanceReset {
            id: 3,
            reset_period_days: 5,
            reset_anchor_at: ANCHOR,
            lockout_group: None,
        };
        let all = vec![bd.clone(), hy, ony.clone()];
        let now = ANCHOR + DAY_MS;
        let scope = lockout_scope(&bd, &all, now);
        assert!(has_lockout(&scope, &[(2, ANCHOR)]), "comparten grupo");
        assert!(!has_lockout(&scope, &[(3, ANCHOR)]), "otra instancia");
        assert!(
            !has_lockout(&scope, &[(1, ANCHOR - 7 * DAY_MS)]),
            "periodo anterior"
        );
        let scope = lockout_scope(&ony, &all, now);
        assert_eq!(scope, vec![(3, ANCHOR)]);
    }

    proptest! {
        #[test]
        fn now_is_inside_its_period(anchor in -1_000_000_000_000i64..2_000_000_000_000, days in 1u32..30, delta in -5_000_000_000_000i64..5_000_000_000_000) {
            let now = anchor + delta;
            let start = period_start(anchor, days, now);
            prop_assert!(start <= now);
            prop_assert!(now < period_end(anchor, days, now));
            prop_assert_eq!((start - anchor).rem_euclid(i64::from(days) * DAY_MS), 0);
        }
    }
}
