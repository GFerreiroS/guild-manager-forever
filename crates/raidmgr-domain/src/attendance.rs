//! Estadísticas de asistencia (Q12): de las raids terminadas en las que un pj estuvo convocado
//! y se marcó su asistencia, qué porcentaje vino. Llegar tarde cuenta como venir; una ausencia
//! justificada no cuenta ni a favor ni en contra.

/// Semanas que se pueden elegir para la estadística.
pub const WINDOW_WEEKS: [i64; 3] = [4, 8, 12];
/// Semanas por defecto.
pub const DEFAULT_WEEKS: i64 = 8;

/// Elige una ventana válida (la de por defecto si no lo es).
pub fn window_weeks(requested: Option<i64>) -> i64 {
    requested
        .filter(|w| WINDOW_WEEKS.contains(w))
        .unwrap_or(DEFAULT_WEEKS)
}

/// Asistencia marcada de un pj en un periodo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AttendanceCount {
    pub present: i64,
    pub late: i64,
    pub no_show: i64,
    pub excused: i64,
}

impl AttendanceCount {
    /// Raids que cuentan para el porcentaje (sin las justificadas).
    pub fn counted(self) -> i64 {
        self.present + self.late + self.no_show
    }

    /// Porcentaje (redondeado) que vino; `None` si no hay raids que cuenten.
    pub fn rate(self) -> Option<i64> {
        let n = self.counted();
        (n > 0).then(|| ((self.present + self.late) * 100 + n / 2) / n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_counts_as_coming_and_excused_does_not_count() {
        let c = AttendanceCount {
            present: 5,
            late: 1,
            no_show: 2,
            excused: 3,
        };
        assert_eq!(c.counted(), 8);
        assert_eq!(c.rate(), Some(75));
        let only_excused = AttendanceCount {
            excused: 2,
            ..AttendanceCount::default()
        };
        assert_eq!(only_excused.rate(), None);
        let two_of_three = AttendanceCount {
            present: 2,
            no_show: 1,
            ..AttendanceCount::default()
        };
        assert_eq!(two_of_three.rate(), Some(67));
    }

    #[test]
    fn window_falls_back_to_the_default() {
        assert_eq!(window_weeks(Some(4)), 4);
        assert_eq!(window_weeks(Some(5)), DEFAULT_WEEKS);
        assert_eq!(window_weeks(None), DEFAULT_WEEKS);
    }
}
