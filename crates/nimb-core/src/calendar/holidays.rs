//! Holidays of the chosen countries and the days that the user has added.

use serde::{Deserialize, Serialize};

use super::{date::Date, ical};

/// What a day is in one country.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Day {
    pub date: Date,
    pub name: String,
    /// Nobody works. The others are only remembered, such as Mother's Day.
    pub off: bool,
}

/// A day of the user's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct OwnDay {
    pub name: String,
    #[serde(with = "as_text")]
    pub date: Date,
    #[serde(default)]
    pub yearly: bool,
}

/// A day as it is shown, once for all countries that have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holiday {
    pub date: Date,
    pub name: String,
    /// The names of the countries in the order of the user. Empty for an own day.
    pub places: Vec<&'static str>,
    pub off: bool,
}

impl OwnDay {
    /// Its day in a year. The 29th of February is the 28th in the years without it.
    pub fn in_year(&self, year: i32) -> Option<Date> {
        let (first, month, day) = self.date.parts();
        if !self.yearly {
            return (first == year).then_some(self.date);
        }
        Date::new(year, month, day).or_else(|| Date::new(year, month, day - 1))
    }
}

/// Reads the calendar of one country. With `russian`, names that came in English are translated if
/// they are known.
pub fn read(text: &str, russian: bool) -> Vec<Day> {
    let far = (Date::from_days(-25_000), Date::from_days(200_000));
    let mut days = Vec::new();
    for entry in ical::read(text, |_| 0) {
        let name = entry.title.trim();
        if name.is_empty() || !is_holiday(name) {
            continue;
        }
        let name = if russian { translated(name) } else { name.to_owned() };
        // The first line says what kind of day it is, in the language of the file.
        let kind = entry.notes.to_lowercase();
        let off = !kind.starts_with("observance") && !kind.starts_with("неофициальн");
        for start in entry.starts(far.0, far.1) {
            let length = (entry.end.since(entry.start) / (24 * 60)).clamp(1, 60);
            days.extend((0..length).map(|day| Day {
                date: start.date.plus(day),
                name: name.clone(),
                off,
            }));
        }
    }
    days.sort_by(|a, b| (a.date, !a.off, &a.name).cmp(&(b.date, !b.off, &b.name)));
    days.dedup_by(|a, b| a.date == b.date && a.name == b.name);
    days
}

/// The holidays of a range of days, both ends included. `countries` are in the order of the user.
/// A day that several countries call the same is there once.
pub fn between(
    countries: &[(&'static str, &[Day])],
    own: &[OwnDay],
    observances: bool,
    from: Date,
    to: Date,
) -> Vec<Holiday> {
    let mut found: Vec<Holiday> = Vec::new();
    for year in from.year()..=to.year() {
        for day in own {
            if let Some(date) = day.in_year(year).filter(|date| (from..=to).contains(date)) {
                found.push(Holiday { date, name: day.name.clone(), places: Vec::new(), off: true });
            }
        }
    }
    let first = found.len();
    for (place, days) in countries {
        let start = days.partition_point(|day| day.date < from);
        for day in days[start..].iter().take_while(|day| day.date <= to) {
            if !day.off && !observances {
                continue;
            }
            let name = day.name.to_lowercase();
            let same = found[first..]
                .iter_mut()
                .find(|other| other.date == day.date && other.name.to_lowercase() == name);
            if let Some(same) = same {
                if !same.places.contains(place) {
                    same.places.push(place);
                }
                same.off |= day.off;
            } else {
                found.push(Holiday {
                    date: day.date,
                    name: day.name.clone(),
                    places: vec![place],
                    off: day.off,
                });
            }
        }
    }
    // Within a day the own ones come first, then the days off. The sort keeps the order otherwise.
    found.sort_by_key(|day| (day.date, !day.places.is_empty(), !day.off));
    found
}

/// Whether the file means something to celebrate. Days that are worked instead of others and the
/// change of the clocks are in there as well.
fn is_holiday(name: &str) -> bool {
    let name = name.to_lowercase();
    let worked = (name.contains("working day") && !name.contains("non-working"))
        // Without the first letter, which is a Latin one in some files.
        || ((name.contains("абочих дней") || name.contains("абочий день"))
            && !name.contains("нерабоч"));
    let clocks = name.contains("daylight saving") || name.contains("летнее время");
    !worked && !clocks
}

/// The Russian name of a day. What is not known stays as it is.
fn translated(name: &str) -> String {
    let name = name.replace('’', "'");
    if name.chars().any(|letter| ('а'..='я').contains(&letter)) {
        return tidy(&name);
    }
    let known = |name: &str| {
        let is = |(english, _): &&(&str, &str)| english.eq_ignore_ascii_case(name);
        NAMES.iter().find(is).map(|(_, russian)| *russian)
    };
    if let Some(russian) = known(&name) {
        return russian.to_owned();
    }
    // What is said about a day beside its name.
    let mut rest = name.as_str();
    let mut notes: Vec<&str> = Vec::new();
    while let Some((shorter, note)) = without_note(rest) {
        if !note.is_empty() && !notes.contains(&note) {
            notes.push(note);
        }
        rest = shorter;
        if known(rest).is_some() {
            break;
        }
    }
    let Some(russian) = known(rest) else { return name };
    if notes.is_empty() {
        return russian.to_owned();
    }
    notes.reverse();
    format!("{russian} ({})", notes.join(", "))
}

/// Takes one remark off a name.
fn without_note(name: &str) -> Option<(&str, &'static str)> {
    const BEFORE: [(&str, &str); 5] = [
        ("Day off for ", "перенос"),
        ("Substitute Holiday for ", "перенос"),
        ("Substitute Day for ", "перенос"),
        ("Day off in lieu of ", "перенос"),
        ("The ", ""),
    ];
    const AFTER: [(&str, &str); 13] = [
        (" (tentative)", "примерно"),
        (" (observed)", "перенос"),
        (" (substitute)", "перенос"),
        (" (substitute day)", "перенос"),
        (" (in lieu)", "перенос"),
        (" (regional holiday)", "не везде"),
        (" (half-day)", "полдня"),
        (" (Day 2)", "2-й день"),
        (" (Day 3)", "3-й день"),
        (" (Orthodox)", "православие"),
        (" observed", "перенос"),
        (" Joint Holiday", ""),
        (" Holiday", ""),
    ];
    let cut = |text: &'static str, start: bool| {
        let at = if start { text.len() } else { name.len().checked_sub(text.len())? };
        let (first, last) = name.split_at_checked(at)?;
        let (mark, rest) = if start { (first, last) } else { (last, first) };
        (mark.eq_ignore_ascii_case(text) && !rest.trim().is_empty()).then_some(rest)
    };
    let before = BEFORE.iter().find_map(|(text, note)| Some((cut(text, true)?, *note)));
    before.or_else(|| AFTER.iter().find_map(|(text, note)| Some((cut(text, false)?, *note))))
}

/// The Russian files write some names in small letters, and some with a Latin P.
fn tidy(name: &str) -> String {
    let name = name.replace(" перенесенный выходной день", " (перенос)");
    let name = name.replace("(замена)", "(перенос)").replace("(предположительно)", "(примерно)");
    let mut letters = name.chars();
    let first = match letters.next() {
        Some('P') => "Р".to_owned(),
        Some(letter) => letter.to_uppercase().collect(),
        None => String::new(),
    };
    // Both ways are in use, and the same day of two countries must be the same.
    (first + letters.as_str()).replace("Новый Год", "Новый год")
}

/// Common names in the files, which are often in English also for other languages.
const NAMES: &[(&str, &str)] = &[
    ("New Year's Day", "Новый год"),
    ("New Year", "Новый год"),
    ("New Year's", "Новый год"),
    ("Western New Year's Day", "Новый год"),
    ("New Year's Eve", "Канун Нового года"),
    ("New Year Special", "Новогодние каникулы"),
    ("Day after New Year's Day", "Второй день Нового года"),
    ("Orthodox New Year", "Старый Новый год"),
    ("Christmas Day", "Рождество"),
    ("Christmas", "Рождество"),
    ("Christmas Eve", "Сочельник"),
    ("Boxing Day", "День подарков"),
    ("Day After Christmas", "Второй день Рождества"),
    ("Second Day of Christmas", "Второй день Рождества"),
    ("St. Stephen's Day", "День святого Стефана"),
    ("St Stephen's Day", "День святого Стефана"),
    ("Orthodox Christmas Day", "Православное Рождество"),
    ("Orthodox Christmas", "Православное Рождество"),
    ("Orthodox Christmas Eve", "Православный сочельник"),
    ("Epiphany", "Богоявление"),
    ("Orthodox Epiphany", "Крещение"),
    ("Easter Sunday", "Пасха"),
    ("Easter", "Пасха"),
    ("Easter Monday", "Пасхальный понедельник"),
    ("Easter Tuesday", "Пасхальный вторник"),
    ("Good Friday", "Страстная пятница"),
    ("Maundy Thursday", "Чистый четверг"),
    ("Holy Thursday", "Чистый четверг"),
    ("Holy Saturday", "Страстная суббота"),
    ("Black Saturday", "Страстная суббота"),
    ("Easter Saturday", "Страстная суббота"),
    ("Palm Sunday", "Вербное воскресенье"),
    ("Orthodox Easter Sunday", "Православная Пасха"),
    ("Orthodox Easter", "Православная Пасха"),
    ("Orthodox Easter Monday", "Православный пасхальный понедельник"),
    ("Orthodox Good Friday", "Православная Страстная пятница"),
    ("Orthodox Holy Saturday", "Православная Страстная суббота"),
    ("Orthodox Pentecost Monday", "Духов день"),
    ("Ash Wednesday", "Пепельная среда"),
    ("Shrove Monday", "Розовый понедельник"),
    ("Shrove Tuesday", "Масленичный вторник"),
    ("Carnival Monday", "Карнавальный понедельник"),
    ("Carnival Tuesday", "Карнавальный вторник"),
    ("Carnival", "Карнавал"),
    ("Ascension Day", "Вознесение"),
    ("Whit Sunday", "Троица"),
    ("Pentecost", "Троица"),
    ("Whit Monday", "Духов день"),
    ("Pentecost Monday", "Духов день"),
    ("Corpus Christi", "Праздник Тела Христова"),
    ("Assumption of Mary", "Успение Богородицы"),
    ("Assumption of the Virgin Mary", "Успение Богородицы"),
    ("Day of the Assumption of Mary", "Успение Богородицы"),
    ("Feast of the Immaculate Conception", "Непорочное зачатие"),
    ("Immaculate Conception", "Непорочное зачатие"),
    ("All Saints' Day", "День всех святых"),
    ("All Souls' Day", "День поминовения"),
    ("Reformation Day", "День Реформации"),
    ("Saint Nicholas Day", "День святого Николая"),
    ("St. Nicholas Day", "День святого Николая"),
    ("St. Patrick's Day", "День святого Патрика"),
    ("St. Martin's Day", "День святого Мартина"),
    ("St Andrew's Day", "День святого Андрея"),
    ("St. Andrew's Day", "День святого Андрея"),
    ("St George's Day", "День святого Георгия"),
    ("St. David's Day", "День святого Давида"),
    ("First Advent Sunday", "Первое воскресенье Адвента"),
    ("Second Advent Sunday", "Второе воскресенье Адвента"),
    ("Third Advent Sunday", "Третье воскресенье Адвента"),
    ("Fourth Advent Sunday", "Четвертое воскресенье Адвента"),
    ("Valentine's Day", "День святого Валентина"),
    ("Halloween", "Хэллоуин"),
    ("April Fools' Day", "День смеха"),
    ("Mother's Day", "День матери"),
    ("Mothers' Day", "День матери"),
    ("Father's Day", "День отца"),
    ("Fathers' Day", "День отца"),
    ("Children's Day", "День детей"),
    ("International Children's Day", "День защиты детей"),
    ("Teachers' Day", "День учителя"),
    ("Teacher's Day", "День учителя"),
    ("Youth Day", "День молодежи"),
    ("Family Day", "День семьи"),
    ("International Women's Day", "Международный женский день"),
    ("Women's Day", "Женский день"),
    ("Labor Day", "День труда"),
    ("Labour Day", "День труда"),
    ("Labour Day/May Day", "День труда"),
    ("International Labor Day", "День труда"),
    ("International Workers' Day", "День труда"),
    ("Workers' Day", "День труда"),
    ("May Day", "Первое мая"),
    ("Independence Day", "День независимости"),
    ("Independence Restoration Day", "День восстановления независимости"),
    ("Republic Day", "День Республики"),
    ("Constitution Day", "День Конституции"),
    ("Constitution Memorial Day", "День Конституции"),
    ("National Day", "Национальный день"),
    ("Statehood Day", "День государственности"),
    ("Unity Day", "День единства"),
    ("Day of German Unity", "День германского единства"),
    ("Flag Day", "День флага"),
    ("Liberation Day", "День освобождения"),
    ("Victory Day", "День Победы"),
    ("WWII Victory Day", "День Победы"),
    ("Armistice Day", "День перемирия"),
    ("Remembrance Day", "День памяти"),
    ("Memorial Day", "День памяти"),
    ("Veterans Day", "День ветеранов"),
    ("Armed Forces Day", "День вооруженных сил"),
    ("Defender of the Fatherland Day", "День защитника Отечества"),
    ("Army Day", "День армии"),
    ("National Day of Mourning", "День траура"),
    ("National Heroes Day", "День героев"),
    ("National Heroes' Day", "День героев"),
    ("Heroes' Day", "День героев"),
    ("Martyrs' Day", "День мучеников"),
    ("Revolution Day", "День революции"),
    ("Election Day", "День выборов"),
    ("Human Rights Day", "День прав человека"),
    ("Earth Day", "День Земли"),
    ("Arbor Day", "День посадки деревьев"),
    ("Public", "Выходной"),
    ("Bank", "Выходной"),
    ("Extra", "Выходной"),
    ("Bridge Public", "Выходной между праздниками"),
    ("Bridge", "Выходной между праздниками"),
    ("Spring Bank", "Весенний выходной"),
    ("Summer Bank", "Летний выходной"),
    ("Early May Bank", "Майский выходной"),
    ("Thanksgiving Day", "День благодарения"),
    ("Day after Thanksgiving", "День после Дня благодарения"),
    ("Black Friday", "Черная пятница"),
    ("Cyber Monday", "Киберпонедельник"),
    ("Martin Luther King Jr. Day", "День Мартина Лютера Кинга"),
    ("Presidents' Day", "День президентов"),
    ("Juneteenth", "Джунтинт"),
    ("Columbus Day", "День Колумба"),
    ("Indigenous Peoples' Day", "День коренных народов"),
    ("Groundhog Day", "День сурка"),
    ("Tax Day", "День налогов"),
    ("Cinco de Mayo", "Синко де Майо"),
    ("Bastille Day", "День взятия Бастилии"),
    ("Australia Day", "День Австралии"),
    ("ANZAC Day", "День АНЗАК"),
    ("Canada Day", "День Канады"),
    ("Victoria Day", "День Виктории"),
    ("King's Birthday", "День рождения короля"),
    ("Queen's Birthday", "День рождения королевы"),
    ("Coronation Day", "День коронации"),
    // The Muslim calendar.
    ("Ramadan Start", "Начало Рамадана"),
    ("Ramadan", "Рамадан"),
    ("Laylat al-Qadr", "Ночь предопределения"),
    ("Eid al-Fitr", "Ураза-байрам"),
    ("Hari Raya Puasa", "Ураза-байрам"),
    ("Idul Fitri", "Ураза-байрам"),
    ("Ramadan Feast", "Ураза-байрам"),
    ("Eid al-Adha", "Курбан-байрам"),
    ("Hari Raya Haji", "Курбан-байрам"),
    ("Sacrifice Feast", "Курбан-байрам"),
    ("Kurban Bayram", "Курбан-байрам"),
    ("Arafat Day", "День Арафата"),
    ("Arafat (Hajj) Day", "День Арафата"),
    ("Muharram", "Мусульманский Новый год"),
    ("Muharram/New Year", "Мусульманский Новый год"),
    ("Islamic New Year", "Мусульманский Новый год"),
    ("Ashura", "Ашура"),
    ("Prophet's Birthday", "День рождения Пророка"),
    ("Prophet Muhammad's Birthday", "День рождения Пророка"),
    ("Milad un-Nabi", "День рождения Пророка"),
    ("Mawlid", "День рождения Пророка"),
    ("Isra and Mi'raj", "Ночь вознесения"),
    // The Jewish calendar.
    ("Rosh Hashana", "Рош ха-Шана"),
    ("Rosh Hashanah", "Рош ха-Шана"),
    ("Yom Kippur", "Йом-Кипур"),
    ("Yom Kippur Eve", "Канун Йом-Кипура"),
    ("Sukkot", "Суккот"),
    ("Simchat Torah", "Симхат Тора"),
    ("Hanukkah", "Ханука"),
    ("Chanukah", "Ханука"),
    ("Purim", "Пурим"),
    ("Passover", "Песах"),
    ("Passover Eve", "Канун Песаха"),
    ("Shavuot", "Шавуот"),
    ("Tisha B'Av", "Тиша бе-Ав"),
    ("Lag BaOmer", "Лаг ба-Омер"),
    ("Lag B'Omer", "Лаг ба-Омер"),
    // Asia.
    ("Chinese New Year", "Китайский Новый год"),
    ("Chinese New Year's Day", "Китайский Новый год"),
    ("Chinese New Year's Eve", "Канун китайского Нового года"),
    ("Lunar New Year", "Китайский Новый год"),
    ("Lunar New Year's Day", "Китайский Новый год"),
    ("Spring Festival", "Китайский Новый год"),
    ("Spring Festival Eve", "Канун китайского Нового года"),
    ("Second Day of Chinese New Year", "Второй день китайского Нового года"),
    ("Third Day of Chinese New Year", "Третий день китайского Нового года"),
    ("Lantern Festival", "Праздник фонарей"),
    ("Qing Ming Jie", "Цинмин"),
    ("Dragon Boat Festival", "Праздник драконьих лодок"),
    ("Mid-Autumn Festival", "Праздник середины осени"),
    ("Double Ninth Festival", "Праздник двойной девятки"),
    ("Chinese Valentine's Day", "Циси"),
    ("Spirit Festival", "Праздник духов"),
    ("Seollal", "Соллаль"),
    ("Chuseok", "Чхусок"),
    ("National Foundation Day", "День основания государства"),
    ("Buddha's Birthday", "День рождения Будды"),
    ("Vesak Day", "Весак"),
    ("Vesak", "Весак"),
    ("Tet", "Тет"),
    ("Vietnamese New Year", "Тет"),
    ("Vietnamese New Year's Eve", "Канун Тета"),
    ("Hung Kings Festival", "День королей Хунгов"),
    ("Spring Equinox", "Весеннее равноденствие"),
    ("Autumn Equinox", "Осеннее равноденствие"),
    ("Coming of Age Day", "День совершеннолетия"),
    ("Emperor's Birthday", "День рождения императора"),
    ("Greenery Day", "День зелени"),
    ("Sea Day", "День моря"),
    ("Mountain Day", "День гор"),
    ("Respect for the Aged Day", "День почитания старших"),
    ("Sports Day", "День спорта"),
    ("Culture Day", "День культуры"),
    ("Labor Thanksgiving Day", "День благодарности за труд"),
    ("Shōwa Day", "День Сёва"),
    ("Diwali", "Дивали"),
    ("Diwali/Deepavali", "Дивали"),
    ("Deepavali", "Дивали"),
    ("Holi", "Холи"),
    ("Dussehra", "Дасара"),
    ("Mahatma Gandhi Jayanti", "День рождения Махатмы Ганди"),
    ("Nowruz", "Навруз"),
    ("Nyepi", "Ньепи, день тишины"),
    ("Bali's Day of Silence and Hindu New Year", "Ньепи, день тишины"),
    // Thailand.
    ("Songkran", "Сонгкран"),
    ("Makha Bucha", "Макха Буча"),
    ("Visakha Bucha", "Висакха Буча"),
    ("Asalha Bucha", "Асанха Буча"),
    ("Buddhist Lent Day", "Начало буддийского поста"),
    ("Chakri Day", "День династии Чакри"),
    ("Royal Ploughing Ceremony Day", "Королевская церемония вспашки"),
    ("Queen Suthida's Birthday", "День рождения королевы Сутхиды"),
    ("King Vajiralongkorn's Birthday", "День рождения короля Рамы X"),
    ("Queen Mother's Birthday", "День рождения королевы-матери"),
    ("Anniversary of the Death of King Bhumibol", "День памяти короля Рамы IX"),
    ("Chulalongkorn Day", "День короля Чулалонгкорна"),
    ("King Bhumibol's Birthday", "День рождения короля Рамы IX"),
    ("Loy Krathong", "Лойкратонг"),
];

mod as_text {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    use super::Date;

    pub fn serialize<S: Serializer>(date: &Date, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(date)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Date, D::Error> {
        let text = String::deserialize(deserializer)?;
        Date::parse(&text).ok_or_else(|| D::Error::custom("not a day"))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn date(year: i32, month: u8, day: u8) -> Date {
        Date::new(year, month, day).unwrap()
    }

    fn file(days: &[(&str, &str, &str)]) -> String {
        let event = |(date, name, kind): &(&str, &str, &str)| {
            format!(
                "BEGIN:VEVENT\r\nDTSTART;VALUE=DATE:{date}\r\nSUMMARY:{name}\r\n\
                 DESCRIPTION:{kind}\r\nEND:VEVENT\r\n"
            )
        };
        days.iter().map(event).collect()
    }

    #[test]
    fn names_are_translated() {
        for (name, russian) in [
            ("New Year's Day", "Новый год"),
            ("New Year’s Day", "Новый год"),
            ("Day off for New Year's Day", "Новый год (перенос)"),
            ("Substitute Holiday for Constitution Day", "День Конституции (перенос)"),
            ("Labor Day observed", "День труда (перенос)"),
            ("Eid al-Adha Holiday (tentative)", "Курбан-байрам (примерно)"),
            ("Good Friday (Orthodox)", "Страстная пятница (православие)"),
            ("Epiphany (regional holiday)", "Богоявление (не везде)"),
            ("Songkran Holiday", "Сонгкран"),
            ("The Queen Mother's Birthday", "День рождения королевы-матери"),
            ("Day off for The Queen Mother's Birthday", "День рождения королевы-матери (перенос)"),
            ("Bridge Public holiday", "Выходной между праздниками"),
            ("New Year Special Holiday", "Новогодние каникулы"),
            ("Pождество", "Рождество"),
            ("канун Нового года", "Канун Нового года"),
            ("Новый Год перенесенный выходной день", "Новый год (перенос)"),
            // What nobody knows stays.
            ("Svetitskhovloba", "Svetitskhovloba"),
            ("Holiday", "Holiday"),
            ("Day off for ", "Day off for "),
        ] {
            assert_eq!(translated(name), russian, "{name}");
        }
        let mut names: Vec<_> = NAMES.iter().map(|(name, _)| name.to_lowercase()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), NAMES.len());
        // The table is for names as they come, so nothing in it may be out of reach.
        for (english, russian) in NAMES {
            assert_eq!(translated(english), *russian);
        }
    }

    #[test]
    fn a_file_gives_days_in_order_and_only_real_ones() {
        let days = read(
            &file(&[
                ("20270101", "New Year's Day", "Public holiday"),
                ("20261224", "Christmas Eve", "Observance\\nTo hide observances\\, go"),
                ("20261226", "Extra Working Day", "Public holiday"),
                ("20270328", "Daylight Saving Time starts", "Observance"),
                ("20261227", "Pабочих дней", "Государственный праздник"),
                ("20270308", "день семьи", "Неофициальный праздник\\nЧтобы скрыть"),
            ]),
            true,
        );
        let short: Vec<_> = days.iter().map(|day| (&*day.name, day.off)).collect();
        assert_eq!(short, [("Сочельник", false), ("Новый год", true), ("День семьи", false)]);
        assert_eq!(days[1].date, date(2027, 1, 1));
        assert_eq!(
            read(&file(&[("20270101", "New Year's Day", "")]), false)[0].name,
            "New Year's Day"
        );
        assert!(read("<html>Not found</html>", true).is_empty());
    }

    #[test]
    fn countries_with_the_same_day_share_a_line() {
        let thai = read(
            &file(&[
                ("20261231", "New Year's Eve", "Public holiday"),
                ("20270101", "New Year's Day", "Public holiday"),
                ("20270214", "Valentine's Day", "Observance"),
            ]),
            true,
        );
        let russian = read(
            &file(&[
                ("20261231", "Новогодние каникулы", "Государственный праздник"),
                ("20270101", "Новый Год", "Государственный праздник"),
            ]),
            true,
        );
        let own = [
            OwnDay { name: "Мама".to_owned(), date: date(1960, 1, 1), yearly: true },
            OwnDay { name: "Однажды".to_owned(), date: date(2026, 1, 1), yearly: false },
            OwnDay { name: "Скачок".to_owned(), date: date(2024, 2, 29), yearly: true },
        ];
        let countries = [("Таиланд", &thai[..]), ("Россия", &russian[..])];
        let all = between(&countries, &own, true, date(2026, 12, 30), date(2027, 3, 1));
        let lines: Vec<_> =
            all.iter().map(|day| (day.date.day(), &*day.name, day.places.join("+"))).collect();
        assert_eq!(
            lines,
            [
                (31, "Канун Нового года", "Таиланд".to_owned()),
                (31, "Новогодние каникулы", "Россия".to_owned()),
                (1, "Мама", String::new()),
                (1, "Новый год", "Таиланд+Россия".to_owned()),
                (14, "День святого Валентина", "Таиланд".to_owned()),
                (28, "Скачок", String::new()),
            ]
        );
        let off = between(&countries, &[], false, date(2027, 1, 2), date(2027, 3, 1));
        assert!(off.is_empty());
    }

    #[test]
    fn own_days_are_stored_as_text() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct File {
            days: Vec<OwnDay>,
        }
        let file = File {
            days: vec![OwnDay {
                name: "Мама".to_owned(), date: date(1960, 5, 3), yearly: true
            }],
        };
        let text = toml::to_string(&file).unwrap();
        assert!(text.contains("date = \"1960-05-03\""), "{text}");
        assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
        assert!(toml::from_str::<File>("[[days]]\nname = \"a\"\ndate = \"2026-02-30\"").is_err());
    }
}
