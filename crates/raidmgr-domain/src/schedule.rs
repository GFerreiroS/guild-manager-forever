//! Series de eventos y conversión de hora local a UTC (invariantes 17 y 18).
//!
//! La hora local de una serie se convierte a UTC con la zona IANA de la guild **en la fecha
//! de cada ocurrencia**, así los cambios de horario de verano se aplican solos.

use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};

use crate::{DomainError, DomainResult, Millis};

/// Carga una zona horaria IANA.
pub fn timezone(name: &str) -> DomainResult<TimeZone> {
    TimeZone::get(name).map_err(|_| DomainError::UnknownTimezone(name.to_owned()))
}

/// Parsea `HH:MM`.
pub fn parse_local_time(s: &str) -> DomainResult<Time> {
    let (h, m) = s
        .trim()
        .split_once(':')
        .ok_or(DomainError::InvalidDateTime)?;
    let h: i8 = h.parse().map_err(|_| DomainError::InvalidDateTime)?;
    let m: i8 = m.parse().map_err(|_| DomainError::InvalidDateTime)?;
    Time::new(h, m, 0, 0).map_err(|_| DomainError::InvalidDateTime)
}

/// Parsea `YYYY-MM-DD`.
pub fn parse_date(s: &str) -> DomainResult<Date> {
    s.trim()
        .parse::<Date>()
        .map_err(|_| DomainError::InvalidDateTime)
}

/// Fecha y hora locales de la guild → instante UTC en ms.
///
/// Si la hora no existe (salto de primavera) se usa la siguiente válida; si existe dos veces
/// (otoño), la primera.
pub fn local_to_utc(date: Date, time: Time, tz: &TimeZone) -> DomainResult<Millis> {
    let zoned = date
        .to_datetime(time)
        .to_zoned_datetime(tz.clone())
        .map_err(|_| DomainError::InvalidDateTime)?;
    Ok(zoned.timestamp().as_millisecond())
}

/// Instante UTC → fecha local de la guild.
pub fn local_date(at: Millis, tz: &TimeZone) -> DomainResult<Date> {
    let ts = Timestamp::from_millisecond(at).map_err(|_| DomainError::InvalidDateTime)?;
    Ok(ts.to_zoned_datetime(tz.clone()).date())
}

/// Instante UTC → (fecha, hora) locales.
pub fn local_datetime(at: Millis, tz: &TimeZone) -> DomainResult<jiff::civil::DateTime> {
    let ts = Timestamp::from_millisecond(at).map_err(|_| DomainError::InvalidDateTime)?;
    Ok(ts.to_zoned_datetime(tz.clone()).datetime())
}

/// Día ISO (1 = lunes … 7 = domingo).
pub fn iso_weekday(date: Date) -> u8 {
    date.weekday().to_monday_one_offset() as u8
}

/// Regla de una serie semanal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesRule {
    /// 1 = lunes … 7 = domingo.
    pub weekday: u8,
    pub local_time: Time,
    pub starts_on: Date,
    pub ends_on: Option<Date>,
}

impl SeriesRule {
    pub fn validate(&self) -> DomainResult<()> {
        if !(1..=7).contains(&self.weekday) {
            return Err(DomainError::InvalidValue {
                field: "weekday",
                value: self.weekday.to_string(),
            });
        }
        if self.ends_on.is_some_and(|e| e < self.starts_on) {
            return Err(DomainError::InvalidDateTime);
        }
        Ok(())
    }
}

/// Una ocurrencia: fecha local y su inicio en UTC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    pub date: Date,
    pub starts_at: Millis,
}

/// Ocurrencias de la serie con fecha local en `[from, until]`.
pub fn occurrences(
    rule: &SeriesRule,
    tz: &TimeZone,
    from: Date,
    until: Date,
) -> DomainResult<Vec<Occurrence>> {
    rule.validate()?;
    let weekday = Weekday::from_monday_one_offset(rule.weekday as i8)
        .map_err(|_| DomainError::InvalidDateTime)?;
    let start = from.max(rule.starts_on);
    let end = rule.ends_on.map_or(until, |e| e.min(until));
    // Primer día de la semana pedido a partir de `start`.
    let mut date = if start.weekday() == weekday {
        start
    } else {
        start
            .nth_weekday(1, weekday)
            .map_err(|_| DomainError::InvalidDateTime)?
    };
    let mut out = Vec::new();
    while date <= end {
        out.push(Occurrence {
            date,
            starts_at: local_to_utc(date, rule.local_time, tz)?,
        });
        date = date
            .checked_add(7.days())
            .map_err(|_| DomainError::InvalidDateTime)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn madrid() -> TimeZone {
        timezone("Europe/Madrid").unwrap_or(TimeZone::UTC)
    }

    #[test]
    fn unknown_timezone() {
        assert_eq!(
            timezone("Mars/Olympus").err(),
            Some(DomainError::UnknownTimezone("Mars/Olympus".into()))
        );
    }

    #[test]
    fn parse_helpers() {
        assert!(parse_local_time("22:00").is_ok());
        assert!(parse_local_time("25:00").is_err());
        assert!(parse_local_time("2200").is_err());
        assert!(parse_date("2026-12-09").is_ok());
        assert!(parse_date("2026-13-09").is_err());
    }

    /// "Una serie de miércoles 22:00 sigue a las 22:00 tras el cambio de hora" (roadmap, paso 9).
    #[test]
    fn wednesday_22_survives_dst() {
        let tz = madrid();
        let rule = SeriesRule {
            weekday: 3,
            local_time: parse_local_time("22:00").unwrap_or(Time::midnight()),
            starts_on: parse_date("2027-03-01").unwrap_or_default(),
            ends_on: None,
        };
        let occ = occurrences(
            &rule,
            &tz,
            parse_date("2027-03-15").unwrap_or_default(),
            parse_date("2027-04-10").unwrap_or_default(),
        )
        .unwrap_or_default();
        // 17, 24 y 31 de marzo, 7 de abril. El cambio de hora en Europa es el 28 de marzo de 2027.
        let dates: Vec<String> = occ.iter().map(|o| o.date.to_string()).collect();
        assert_eq!(
            dates,
            ["2027-03-17", "2027-03-24", "2027-03-31", "2027-04-07"]
        );
        for o in &occ {
            let local = local_datetime(o.starts_at, &tz).unwrap_or_default();
            assert_eq!((local.hour(), local.minute()), (22, 0), "{}", o.date);
            assert_eq!(iso_weekday(o.date), 3);
        }
        // En UTC son las 21:00 antes del cambio y las 20:00 después.
        let utc_hour =
            |ms: Millis| local_datetime(ms, &TimeZone::UTC).map_or(-1, jiff::civil::DateTime::hour);
        assert_eq!(utc_hour(occ[1].starts_at), 21);
        assert_eq!(utc_hour(occ[2].starts_at), 20);
    }

    #[test]
    fn series_bounds() {
        let tz = TimeZone::UTC;
        let rule = SeriesRule {
            weekday: 1,
            local_time: Time::midnight(),
            starts_on: parse_date("2026-12-10").unwrap_or_default(),
            ends_on: Some(parse_date("2026-12-28").unwrap_or_default()),
        };
        let occ = occurrences(
            &rule,
            &tz,
            parse_date("2026-12-01").unwrap_or_default(),
            parse_date("2027-02-01").unwrap_or_default(),
        )
        .unwrap_or_default();
        let dates: Vec<String> = occ.iter().map(|o| o.date.to_string()).collect();
        assert_eq!(dates, ["2026-12-14", "2026-12-21", "2026-12-28"]);
        let bad = SeriesRule {
            ends_on: Some(parse_date("2026-12-01").unwrap_or_default()),
            ..rule
        };
        assert!(bad.validate().is_err());
    }

    #[test]
    fn spring_gap_moves_forward() {
        // 28 de marzo de 2027 a las 02:30 no existe en Madrid.
        let tz = madrid();
        let at = local_to_utc(
            parse_date("2027-03-28").unwrap_or_default(),
            parse_local_time("02:30").unwrap_or(Time::midnight()),
            &tz,
        );
        let local = at
            .and_then(|ms| local_datetime(ms, &tz))
            .unwrap_or_default();
        assert_eq!(local.hour(), 3);
    }
}
