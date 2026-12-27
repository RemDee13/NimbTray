"""Writes crates/nimb-core/data/cities.txt from the GeoNames file cities15000.txt.

    python3 -I xtask/places/cities.py <folder with cities15000.txt>

GeoNames (https://www.geonames.org) is published under CC BY 4.0. The main cities are in
places.txt, which is written by hand. This adds every other city with 100,000 people or more.
GeoNames does not say which language a name belongs to, so the Russian one is chosen by the rules
of Russian transcription. Names that the rules get wrong are in corrections.txt. Without a name that
can be trusted the field stays empty, and the program shows the other one.

The map takes the zone of a dot from the nearest place it knows. Where that is a place with another
time, the list also gets a point without a name.
"""

import collections
import math
import pathlib
import re
import sys
import unicodedata
from datetime import datetime, timezone
from zoneinfo import ZoneInfo

HERE = pathlib.Path(__file__).resolve().parent
DATA = HERE.parent.parent / "crates/nimb-core/data"
SMALLEST = 100_000
# Parts of a city, and places that are gone.
NO_CITY = {"PPLX", "PPLH", "PPLQ", "PPLW"}
# So many degrees apart two places with one name are the same.
SAME = 0.4
# What the database calls differently now, or where the clock on the wall shows another time.
ZONES = {"Asia/Urumqi": "Asia/Shanghai", "Africa/Ceuta": "Europe/Madrid"}
# Letters that people in these countries write themselves. Everything else is a transcription.
LETTERS = set("áàâãäåæçčćđðéèêëěėęíìîïıİñńňóòôõöøőœřśšşșßťţțúùûüůűýžźżłľăąğ")


def read(path):
    for line in open(path, encoding="utf-8"):
        fields = line.rstrip("\n").split("\t")
        yield {
            "name": fields[1],
            "ascii": fields[2],
            "others": [name.strip() for name in fields[3].split(",")],
            "at": (float(fields[4]), float(fields[5])),
            "kind": fields[7],
            "country": fields[8],
            "state": fields[10],
            "people": int(fields[14] or 0),
            "zone": ZONES.get(fields[17], fields[17]),
        }


def far(a, b):
    across = abs(a[1] - b[1])
    return math.hypot(a[0] - b[0], min(across, 360 - across) * math.cos(math.radians(a[0])))


def plain(text):
    text = unicodedata.normalize("NFD", text.lower())
    return "".join(letter for letter in text if letter.isalnum())


# ---- Russian names ----

RUSSIAN = re.compile(r"[А-ЯЁ][А-Яа-яЁё \-’'.]*")
# "City" in Erzya, Mongolian, Kyrgyz and other languages that have no letters of their own here.
CITY = re.compile(r" (ош|хот|шаары|хула|орн|ола|кар|ошо)$", re.I)

LATIN = dict(
    zip(
        "абвгдеёжзийклмнопрстуфхцчшщъыьэюя",
        "a b v g d e e zh z i i k l m n o p r s t u f h ts ch sh sch _ i _ e yu ya".split(),
    )
)


def latin(text):
    text = text.lower().replace("дж", "ж").replace("ия", "иа").replace("ье", "ие")
    text = text.replace("ч", "ch").replace("ы", "y").replace("ий", "y").replace("й", "y")
    return "".join(LATIN.get(letter, letter) for letter in text).replace("_", "")


SLAVIC = "RU UA BY KZ KG UZ TM".split()


def sounds(text, slavic=False):
    """The name in Latin letters as a Russian would write the sounds."""
    text = plain(text)
    if not slavic:
        text = text.replace("y", "i")
    for old, new in [("yy", "y"), ("iy", "y"), ("shch", "sch"), ("ţ", "ts"),
                     ("kh", "h"), ("ph", "f"), ("w", "v"), ("q", "k"), ("x", "ks"),
                     ("ch", "\0"), ("c", "k"), ("\0", "ch"), ("j", "zh")]:
        text = text.replace(old, new)
    return text


def distance(a, b):
    above = list(range(len(b) + 1))
    for row, left in enumerate(a, 1):
        line = [row]
        for column, right in enumerate(b, 1):
            line.append(min(above[column] + 1, line[-1] + 1, above[column - 1] + (left != right)))
        above = line
    return above[-1]


def syllables():
    """Chinese syllables in the transcription of Palladius."""
    first = dict(b="б", p="п", m="м", f="ф", d="д", t="т", n="н", l="л", g="г", k="к", h="х",
                 zh="чж", ch="ч", sh="ш", r="ж", z="цз", c="ц", s="с", j="цз", q="ц", x="с")
    rest = dict(a="а", o="о", e="э", ai="ай", ei="эй", ao="ао", ou="оу", an="ань", en="энь",
                ang="ан", eng="эн", ong="ун", i="и", ia="я", ie="е", iao="яо", iu="ю", ian="янь",
                iang="ян", ing="ин", iong="юн", u="у", ua="уа", uo="о", uai="уай", ui="уй",
                uan="уань", un="унь", uang="уан")
    rest["in"] = "инь"
    table = {a + b: c + d for a, c in first.items() for b, d in rest.items()}
    for soft in "jqx":
        for end, sound in dict(u="юй", uan="юань", ue="юэ", un="юнь").items():
            table[soft + end] = first[soft] + sound
    table |= dict(zi="цзы", ci="цы", si="сы", hui="хуэй", lu="лу", nu="ну", lv="люй", nv="нюй",
                  wu="у", wa="ва", wo="во", wai="вай", wei="вэй", wan="вань", wen="вэнь",
                  wang="ван", weng="вэн", ya="я", yan="янь", yang="ян", yao="яо", ye="е", yi="и",
                  yin="инь", ying="ин", yong="юн", you="ю", yu="юй", yuan="юань", yue="юэ",
                  yun="юнь", er="эр", e="э", a="а", ai="ай", an="ань", ang="ан", ao="ао", ou="оу")
    return table


CHINESE = syllables()


def chinese(text):
    """The first way to divide the name into syllables, long ones before short ones."""
    if "'" in text or "’" in text:
        # The sign that keeps two syllables apart, as in Xi'an.
        parts = [chinese(part) for part in re.split("['’]", text)]
        return "".join(part.lower() for part in parts) if all(parts) else None
    text = plain(text)

    def divide(at):
        if at == len(text):
            return []
        for size in range(min(6, len(text) - at), 0, -1):
            sound = CHINESE.get(text[at : at + size])
            if sound:
                others = divide(at + size)
                if others is not None:
                    return [sound, *others]
        return None

    parts = divide(0)
    if not parts:
        return None
    name = ""
    for part in parts:
        name += ("ъ" if name.endswith("н") and part[0] in "аоуэияею" else "") + part
    return name


def by_rules(rules):
    return lambda text: apply(rules, unicodedata.normalize("NFC", text.lower()))


def apply(rules, text):
    for old, new in rules:
        text = re.sub(old, new, text)
    return text


VOWELS = "[aeiouáéíóúâêôãõyаеиоуэюяыё]"
SPANISH = by_rules([
    (" city$", ""), (r"\bciudad\b", "сьюдад"), (r"i[oó](?=n\b)", "ьо"), (r"(?<=[bcdlmnpst])ia(?=\w)", "ья"),
    ("(?<=[aeiou])ya", "я"),
    (r"[áà]", "a"), ("é", "e"), ("í", "i"), ("ó", "o"), ("ú", "u"), (r"\bhu(?=[aeio])", "у"),
    (r"\bll", "ль"), ("ll", "ль"), ("ñ", "нь"), ("ch", "ч"), ("qu(?=[ei])", "к"), ("gu(?=[ei])", "г"),
    ("g(?=[ei])", "х"), ("c(?=[ei])", "с"), ("j", "х"), ("x", "х"), ("z", "с"), ("h", ""),
    (r"(?<=[aeiou])y\b", "й"), (r"\by", "й"), ("y", "й"), ("ü", "у"), ("льa", "лья"), ("льo", "льо"),
    ("ньa", "нья"), ("ue", "уэ"), (r"\be", "э"), ("ae", "аэ"), ("oe", "оэ"), (r"ia\b", "ия"),
    (r"l(?![aeiouяюиеэ])", "ль"), (r"(?<=[aeou])i(?![aeou])", "й"), *zip("abvgdeiklmnoprstuf", "абвгдеиклмнопрстуф"),
    ("c", "к"), ("w", "у"), (" ", "-"),
])
PORTUGUESE = by_rules([
    ("ções", "сойнс"), ("ão", "ан"), ("[áàâã]", "a"), ("[éê]", "e"), ("í", "i"), ("[óôõ]", "o"), ("ú", "u"),
    ("nh", "нь"), ("lh", "ль"), ("ch", "ш"), ("qu(?=[ei])", "к"), ("gu(?=[ei])", "г"), ("g(?=[ei])", "ж"),
    ("c(?=[ei])", "с"), ("ç", "с"), ("j", "ж"), ("x", "ш"), (r"\bh", ""), ("h", ""), ("ss", "с"),
    (rf"(?<={VOWELS})s(?={VOWELS})", "з"), ("z", "з"), (r"os\b", "ус"), (r"o\b", "у"), ("ьу", "ью"), (r"\bde\b", "ди"),
    (r"e\b", "и"), ("ьa", "ья"), ("ьu", "ью"), ("ьo", "ьо"), ("ue", "уэ"), (r"\be", "э"), (r"ia\b", "ия"),
    (r"(?<=[aeou])i(?![aeou])", "й"), (r"m\b", "н"), *zip("abvgdeiklmnoprstuf", "абвгдеиклмнопрстуф"),
    ("c", "к"), ("y", "и"), ("w", "в"), (" ", "-"),
])
GERMAN = by_rules([
    ("tsch", "ч"), ("sch", "ш"), (r"\bst", "шт"), (r"\bsp", "шп"), ("ei", "ай"), ("e[uü]|äu", "ой"), ("ie", "и"),
    ("ch", "х"), ("ck", "кк"), ("tz", "ц"), ("z", "ц"), (r"\bs(?=[aeiouäöü])", "з"), ("ss|ß", "сс"), ("w", "в"),
    (r"\bv", "ф"), ("ö", "ё"), ("ü", "ю"), ("ä", "е"), (r"(?<=[aeouё])h", ""), ("h", "х"), (r"\be", "э"),
    (r"l(?![aeiouёюайи])", "ль"), ("j", "й"), *zip("abvgdeiklmnoprstuf", "абвгдеиклмнопрстуф"), ("c", "к"),
])
JAPANESE = by_rules([
    (r"(-shi| city|cho-honmachi|cho)$", ""),
    ("ō|ô", "o"), ("ū|û", "u"), (r"n(?=[bmp])", "m"), ("tch", "tч"), ("shi", "си"), ("chi", "ти"), ("tsu", "цу"),
    ("ji", "дзи"), ("sha", "ся"), ("shu", "сю"), ("sho", "сё"), ("cha", "тя"), ("chu", "тю"), ("cho", "тё"),
    ("ja", "дзя"), ("ju", "дзю"), ("jo", "дзё"), (r"\byo", "йо"), ("yo", "ё"), ("ya", "я"), ("yu", "ю"),
    ("z", "дз"), ("wa", "ва"), (rf"(?<={VOWELS})i", "й"), (rf"(?<={VOWELS})e", "э"),
    *zip("abgdehikmnoprstuf", "абгдехикмнопрстуф"),
])

SPEAK_SPANISH = "AR BO CL CO CR CU DO EC ES GT HN MX NI PA PE PR PY SV UY VE".split()
RULES = {
    **dict.fromkeys(["CN", "TW"], chinese),
    **dict.fromkeys(SPEAK_SPANISH, SPANISH),
    **dict.fromkeys(["BR", "PT", "AO", "MZ"], PORTUGUESE),
    **dict.fromkeys(["DE", "AT"], GERMAN),
    "JP": JAPANESE,
}


def russian_names(city):
    names = dict.fromkeys(CITY.sub("", name) for name in city["others"])
    return [name for name in names if RUSSIAN.fullmatch(name) and not name[1:].isupper()]


def oddity(name, city):
    """How little a name looks like Russian. Bulgarian, Belarusian and others have their signs."""
    small = name.lower()
    odd = 3 * len(re.findall("ъ(?![еёюя])", small)) * (city["country"] not in ("CN", "TW"))
    odd += 3 * len(re.findall("[’']", small)) + 2 * len(re.findall("ськ|цьк", small))
    odd += len(re.findall("[бвгджзклмнпрстфхцчшщ]э", small)) * (city["country"] not in ("CN", "TW", "KR"))
    odd += 1.5 * len(re.findall(r"[аоуи]е|\bе", small)) * (city["country"] not in ("RU", "UA", "BY", "KZ", "BG", "RS"))
    odd += 2 * len(re.findall("дж", small)) * (city["country"] in ("CN", "TW", "JP"))
    odd += 1.5 * len(re.findall("[ое]у|уи", small)) * (city["country"] in ("US", "GB", "CA", "AU"))
    odd += 2 * len(re.findall("ий(?![ -]|$)|кх|тс|шч|жэ", small)) * (city["country"] not in SLAVIC)
    odd += 1.5 * len(re.findall("тс|шч|дьй", small)) + len(re.findall("(?<=[бвдзклмнпрст])эр", small))
    odd += 0.7 * small.count(" ") + 2 * bool(re.search("[аеёиоуыэюя]{4}|ьа|ьу|жы|шы|чы|цю|рэ", small))
    # Only Russian and languages that are told apart by other signs have a soft one there.
    odd -= 0.8 * bool(re.search(r"[лнрт]ь(?![яеёюио])", small))
    odd -= 0.3 * ("ё" in small)
    return odd


def is_machine(name, city):
    """Whether somebody wrote the Latin letters one by one, or left out the end of the name."""
    small, latin_name = name.lower(), plain(city["ascii"])
    country = city["country"]
    if country in SLAVIC:
        return False
    english = country in "US GB CA AU NZ IE ZA".split()
    return bool(
        " " in name
        or re.search("ий(?![ -]|$)|ксу|ьюе", small)
        or ("ch" in latin_name and "кх" in small and "kh" not in latin_name)
        or ("j" in latin_name and not re.search("дж|ж|дз|х|цз", small) and country not in EUROPE)
        or ("w" in latin_name and re.search("уа", small) and "ua" not in latin_name and not english)
        or (latin_name[-1] in "aeiou" and small[-1] not in "аеёиоуыэюяй" and country in ASIA)
    )


EUROPE = "DE AT CH NL BE PL CZ SK HU RO BG RS HR SI BA GR AL MK SE NO DK FI EE LV LT IS IT".split()
ASIA = "IN PK BD LK NP ID MY PH MM TH IR IQ JP NG GH KE TZ UG ET SO SD".split()
SMALL_WORDS = {"де", "ди", "да", "до", "ду", "дус", "дас", "дос", "дель", "лос", "лас", "ла", "и", "э"}


def capitals(name):
    """Every part of a name with a capital letter, apart from the small words inside of it."""
    parts = name.split("-")
    return "-".join(part if index and part in SMALL_WORDS else part[:1].upper() + part[1:]
                    for index, part in enumerate(parts))


def russian(city):
    """The Russian name, or nothing if none of the known ones can be trusted."""
    rule = RULES.get(city["country"])
    names = [name for name in russian_names(city) if not is_machine(name, city)]
    wanted = rule(city["name"]) if rule else None
    if rule in (chinese, JAPANESE) and wanted:
        # These rules leave no choice, and what is there is mostly not Russian.
        return capitals(wanted)

    def rating(name):
        if wanted:
            return distance(name.lower().replace(" ", "-"), wanted) + oddity(name, city)
        slavic = city["country"] in SLAVIC
        return distance(sounds(latin(name), slavic), sounds(city["ascii"], slavic)) + oddity(name, city)

    if wanted and (not names or 2 < min(map(rating, names)) < 6) and re.fullmatch("[а-яё-]+", wanted):
        return capitals(wanted)
    if not names:
        return ""
    best = min(names, key=rating)
    # In a Russian text a name begins with this sound and not with the other one.
    if best[0] == "Е" and city["ascii"][0] == "E" and city["country"] not in SLAVIC:
        best = "Э" + best[1:]
    return best


# ---- The list ----


def main_cities():
    """The cities and the countries of places.txt."""
    countries, cities = [], []
    for line in open(DATA / "places.txt", encoding="utf-8"):
        fields = line.rstrip("\n").split("|")
        if line.startswith("#"):
            countries.append(fields[0][1:])
        elif not line.startswith("~"):
            cities.append((countries[-1], fields[0].split("/"), (float(fields[3]), float(fields[4]))))
    return countries, cities


def main_points():
    """Everything in places.txt that has a zone."""
    zone = ""
    for line in open(DATA / "places.txt", encoding="utf-8"):
        fields = line.rstrip("\n").split("|")
        if line.startswith("#"):
            zone = ""
            continue
        if not line.startswith("~"):
            zone = fields[2] or zone
        yield (float(fields[3]), float(fields[4])), fields[0][1:] if fields[0][1:] and line[0] == "~" else zone


CLOCKS = {}


def clock(zone):
    """What tells one time from another: the difference to Greenwich in winter and in summer."""
    if zone not in CLOCKS:
        days = [datetime(2027, month, 15, tzinfo=timezone.utc) for month in (1, 7)]
        CLOCKS[zone] = [day.astimezone(ZoneInfo(zone)).utcoffset() for day in days]
    return CLOCKS[zone]


class Near:
    """The nearest of many points, which are kept in stripes of a few degrees."""

    WIDE = 4

    def __init__(self):
        self.stripes = collections.defaultdict(list)

    def add(self, at, zone):
        self.stripes[int(at[0] // self.WIDE)].append((at, zone))

    def zone(self, at):
        best, found, middle = 1e9, None, int(at[0] // self.WIDE)
        for step in range(180 // self.WIDE):
            if (step - 1) * self.WIDE > best:
                break
            for stripe in {middle - step, middle + step}:
                for point, zone in self.stripes[stripe]:
                    if (size := far(at, point)) < best:
                        best, found = size, zone
        return found


def rounded(at):
    return tuple(round(number, 1) for number in at)


def points_between(cities, chosen, countries):
    """Smaller cities that are nearer to a place with another time than to one with their own."""
    near = Near()
    for at, zone in main_points():
        near.add(at, zone)
    for city in (city for group in chosen.values() for city in group):
        near.add(rounded(city["at"]), city["zone"])
    points = collections.defaultdict(list)
    # A new point may take places from the older ones around it, so once is not enough.
    for _ in range(4):
        for city in cities:
            at = rounded(city["at"])
            if city["country"] in countries and clock(near.zone(at)) != clock(city["zone"]):
                near.add(at, city["zone"])
                points[city["country"]].append((city["zone"], at))
    return points


def is_main(city, cities):
    names = {plain(name) for name in [city["name"], city["ascii"], *city["others"]]}
    return any(
        country == city["country"]
        and far(at, city["at"]) < SAME
        and any(plain(name) in names for name in known)
        for country, known, at in cities
    )


def corrections():
    fixed = {}
    for line in open(HERE / "corrections.txt", encoding="utf-8"):
        if line.strip() and not line.startswith("//"):
            country, name, right, *more = line.rstrip("\n").split("|")
            fixed[country, name] = right, "/".join(more or [name])
    return fixed


# What stands beside the name itself: "city", "town", "district".
BESIDE = {
    "KR": "-si$| City$",
    "JP": "-shi$|cho-honmachi$|(?<=da)cho$|(?<=shi)cho$",
    "PH": " City$",
    "SG": " (New )?Town$| Estate$|^Kampong ",
    "VN": "^Thanh [Pp]ho ",
    "TR": " District$",
}
# Districts with nothing but a number, or a part of a city that is told apart by its first word.
NO_NAME = {
    "FR": r"^Paris \d",
    "VN": "^(Quan|Thi Tran|Huyen|Cam Pha Mines) ?",
    "MY": "^(Kampung|Mukim|Taman|Bandar) ",
    "IN": " (Cantonment|Township|Sadar)$",
}


def shown(city):
    country = city["country"]
    ours = all(ord(letter) < 128 or letter.lower() in LETTERS for letter in city["name"])
    name = city["name"] if ours else city["ascii"]
    if country == "VN":
        # The database writes the crossed letter this way.
        name = name.replace("GJ", "D")
    if name in ("Quezon City", "Mexico City"):
        return name
    # The slash stands between the names of one place, and the first one is shown.
    name = " ".join(name.split()).replace(" / ", "/")
    return re.sub(BESIDE.get(country, "^$"), "", name)


def main(folder):
    countries, known = main_cities()
    fixed = corrections()
    every = sorted(read(pathlib.Path(folder) / "cities15000.txt"), key=lambda city: -city["people"])
    cities = [city for city in every if city["people"] >= SMALLEST and city["kind"] not in NO_CITY]
    chosen = collections.defaultdict(list)
    used, met = set(), set()
    for city in cities:
        country, name = city["country"], shown(city)
        right, names = fixed.get((country, name), (None, name))
        met.add((country, name))
        if right == "-" or country not in countries or is_main(city, known):
            continue
        if re.search(NO_NAME.get(country, "^$"), city["ascii"].replace("GJ", "D")):
            continue
        name_russian = right or russian({**city, "name": name})
        if not name_russian and city["people"] >= 400_000:
            print("no Russian name:", country, name, city["people"], file=sys.stderr)
        same = [other for other in chosen[country] if name in other["shown"].split("/")]
        same += [{"at": at, "zone": None} for c, names, at in known if c == country and name in names]
        if any(far(other["at"], city["at"]) < SAME for other in same):
            continue
        if same:
            # The smaller of two cities with one name is told apart by its state.
            if country != "US":
                if any(other["zone"] != city["zone"] for other in same):
                    print("same name, other zone:", country, name, city["zone"], file=sys.stderr)
                continue
            name = names = f"{name}, {city['state']}"
            name_russian = name_russian and f"{name_russian}, {city['state']}"
        if (country, name) in used:
            continue
        used.add((country, name))
        chosen[country].append({**city, "shown": names if right else name, "russian": name_russian})
    for country, name in fixed.keys() - met:
        print("correction without a city:", country, name, file=sys.stderr)
    points = points_between(every, chosen, countries)
    with open(DATA / "cities.txt", "w", encoding="utf-8") as file:
        for country in countries:
            write(file, country, chosen[country], points[country])
    print(sum(map(len, chosen.values())), "cities", sum(map(len, points.values())), "points",
          file=sys.stderr)


def place(at):
    return "|".join(f"{number:.1f}".removesuffix(".0") for number in at)


def write(file, country, cities, points):
    if not cities and not points:
        return
    file.write(f"#{country}\n")
    # What has one zone comes together, so that the zone is written once.
    for zone in dict.fromkeys(city["zone"] for city in cities):
        given = zone
        for city in cities:
            if city["zone"] == zone:
                file.write(f"{city['shown']}|{city['russian']}|{given}|{place(city['at'])}\n")
                given = ""
        for _, at in (point for point in points if point[0] == zone):
            file.write(f"~|||{place(at)}\n")
    for zone, at in points:
        if all(city["zone"] != zone for city in cities):
            file.write(f"~{zone}|||{place(at)}\n")


main(sys.argv[1])
