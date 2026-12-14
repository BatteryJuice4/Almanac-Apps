#!/usr/bin/env python3
"""Writes the test feeds of Transit into a folder, in GTFS's text files.

    python3 mkhedgely.py hedgely OUT     the made-up buses, train and ferry of Hedgely
    python3 mkhedgely.py random OUT      a tangle of random lines, and OUT/answers.txt: the
                                         earliest arrivals a plain search over every run finds

Hedgely is the town of Maps' test data: its streets and stops exist nowhere."""
import csv
import os
import random
import sys

LAT0, LON0, D = 51.7500, -1.2500, 0.0010


def at(x, y):
    return "%.6f" % (LAT0 + y * D), "%.6f" % (LON0 + x * D * 1.6)


def hms(m):
    return "%02d:%02d:00" % (m // 60, m % 60)


def put(out, name, head, rows):
    with open(os.path.join(out, name), "w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(head.split(","))
        w.writerows(rows)


CAL = "service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date"


def hedgely(out):
    put(out, "agency.txt", "agency_id,agency_name,agency_url,agency_timezone",
        [["H", "Hedgely Buses", "https://hedgely.test", "Europe/London"], ["W", "Wend Valley Railway", "https://wend.test", "Europe/London"]])
    put(out, "calendar.txt", CAL, [["wk", 1, 1, 1, 1, 1, 0, 0, 20261201, 20270331], ["sa", 0, 0, 0, 0, 0, 1, 0, 20261201, 20270331],
                                   ["su", 0, 0, 0, 0, 0, 0, 1, 20261201, 20270331], ["fri", 0, 0, 0, 0, 1, 1, 0, 20261201, 20270331]])
    put(out, "calendar_dates.txt", "service_id,date,exception_type", [["wk", 20261225, 2], ["fri", 20261225, 2], ["su", 20261228, 1], ["wk", 20261228, 2]])
    stops = []

    def stop(i, name, x, y, parent="", platform="", kind=""):
        lat, lon = at(x, y)
        stops.append([i, name, lat, lon, kind, parent, platform])

    stop("mkt1", "Market Place", 8, 10.2)
    stop("mkt2", "Market Place", 8.4, 10.5)
    stop("chr", "Church Road", 10, 14)
    stop("uph", "Upper Hedgely, The Green", 9, 19)
    stop("mill", "Mill Lane", 13, 6)
    stop("stn", "Hedgely Station", 10, 2.6, kind=1)
    stop("p1", "Hedgely Station", 9.8, 2.5, "stn", "1")
    stop("p2", "Hedgely Station", 10.2, 2.7, "stn", "2")
    stop("stb", "Station Road", 10, 4.6)
    stop("cafe", "Café Béa", 3, 12)
    stop("hosp", "Hospital", 25, 12)
    stop("wood", "Long Wood", 18, 15)
    stop("quay", "Wend Quay", 40, 8)
    stop("isl", "Swan Island", 48, 9)
    stop("wen", "Wendmouth", 95, 4, kind=1)
    stop("w3", "Wendmouth", 95, 4, "wen", "3")
    stop("low", "Lower Bramley", 60, 3)
    put(out, "stops.txt", "stop_id,stop_name,stop_lat,stop_lon,location_type,parent_station,platform_code", stops)
    put(out, "routes.txt", "route_id,agency_id,route_short_name,route_long_name,route_type",
        [["r1", "H", "1", "Station - Upper Hedgely", 3], ["r2", "H", "2", "Hospital Circular", 3], ["r12", "H", "12", "Quay Link", 3],
         ["rt", "W", "", "Wend Valley Line", 2], ["f", "H", "Ferry", "Swan Island", 4], ["n", "H", "N1", "Night Bus", 3]])
    trips, times = [], []

    def run(route, service, head, calls, start):
        t = "%s%s%d%s" % (route, service, start, calls[0][0])
        trips.append([route, service, t, head])
        for n, c in enumerate(calls):
            a, d = start + c[1], start + (c[2] if len(c) > 2 else c[1])
            blank = len(c) > 3
            times.append([t, "" if blank else hms(a), "" if blank else hms(d), c[0], n + 1, 1 if n == len(calls) - 1 else 0, 1 if n == 0 else 0])

    up = [("stb", 0), ("mkt1", 4), ("chr", 7), ("uph", 12)]
    down = [("uph", 0), ("chr", 5), ("mkt2", 8), ("stb", 12)]
    for s, gap in (("wk", 15), ("sa", 20), ("su", 60)):
        for m in range(6 * 60 + 30, 23 * 60, gap):
            run("r1", s, "Upper Hedgely", up, m)
            run("r1", s, "Station Road", down, m + 7)
    for m in range(7 * 60, 20 * 60, 30):
        run("r2", "wk", "Hospital", [("cafe", 0), ("mkt1", 6, 8), ("wood", 14, 14, "blank"), ("hosp", 20)], m)
        run("r2", "wk", "Café Béa", [("hosp", 0), ("wood", 6), ("mkt2", 12), ("cafe", 18)], m + 25)
    for m in range(8 * 60 + 10, 18 * 60, 60):
        run("r12", "wk", "Wend Quay", [("mkt1", 0), ("mill", 5), ("quay", 21)], m)
        run("r12", "wk", "Hedgely", [("quay", 0), ("mill", 15), ("mkt2", 21)], m + 35)
        for s in ("wk", "sa"):
            run("f", s, "Swan Island", [("quay", 0), ("isl", 15)], m + 30)
            run("f", s, "Wend Quay", [("isl", 0), ("quay", 15)], m)
    for s in ("wk", "sa", "su"):
        for m in range(6 * 60 + 12, 24 * 60, 60):
            run("rt", s, "Wendmouth", [("p1", 0), ("low", 11, 12), ("w3", 24)], m)
            run("rt", s, "Hedgely", [("w3", 0), ("low", 12, 13), ("p2", 25)], m + 20)
    for m in (23 * 60 + 40, 24 * 60 + 25, 25 * 60 + 10):
        run("n", "fri", "Hospital", [("stb", 0), ("mkt1", 5), ("hosp", 18)], m)
    put(out, "trips.txt", "route_id,service_id,trip_id,trip_headsign", trips)
    put(out, "stop_times.txt", "trip_id,arrival_time,departure_time,stop_id,stop_sequence,pickup_type,drop_off_type", times)
    put(out, "transfers.txt", "from_stop_id,to_stop_id,transfer_type,min_transfer_time", [["p1", "p1", 2, 180]])


def tangle(out):
    """24 places 1.5 km apart but for some pairs, 30 lines; answers by going over all runs."""
    rnd = random.Random(7)
    n = 24
    spots = [((i % 6) * 14, (i // 6) * 14) for i in range(n)]
    for i in (3, 9, 16, 22):  # a short walk from the one before: about 220 m
        spots[i] = (spots[i - 1][0] + 2, spots[i - 1][1])
    put(out, "agency.txt", "agency_id,agency_name,agency_url,agency_timezone", [["R", "Random", "https://r.test", "UTC"]])
    put(out, "calendar.txt", CAL, [["a", 1, 1, 1, 1, 1, 0, 0, 20261201, 20261231], ["b", 0, 0, 0, 0, 0, 1, 1, 20261201, 20261231]])
    put(out, "stops.txt", "stop_id,stop_name,stop_lat,stop_lon", [[i, "Place %02d" % i, *at(*spots[i])] for i in range(n)])
    routes, trips, times, runs = [], [], [], []
    for r in range(30):
        routes.append([r, "R", "L%d" % r, "", 3])
        stops = rnd.sample(range(n), rnd.randint(3, 8))
        for k in range(rnd.randint(3, 14)):
            s = rnd.choice("aab")
            t = rnd.randint(300, 1500)
            calls = []
            for q in stops:
                wait = rnd.choice((0, 0, 0, 2))
                calls.append((q, t, t + wait))
                t += wait + rnd.randint(2, 25)
            tid = "%d-%d" % (r, k)
            trips.append([r, s, tid, ""])
            runs.append((s, calls))
            times += [[tid, hms(a), hms(d), q, i + 1] for i, (q, a, d) in enumerate(calls)]
    put(out, "routes.txt", "route_id,agency_id,route_short_name,route_long_name,route_type", routes)
    put(out, "trips.txt", "route_id,service_id,trip_id,trip_headsign", trips)
    put(out, "stop_times.txt", "trip_id,arrival_time,departure_time,stop_id,stop_sequence", times)
    lines = []
    for _ in range(300):
        a, b = rnd.sample(range(n), 2)
        day = rnd.randint(0, 9)  # after Monday 2026-12-07
        t = rnd.randint(200, 1500)
        lines.append("%d %d %d %d %s" % (a, b, day, t, " ".join(map(str, plain(runs, spots, a, b, day, t)))))
    with open(os.path.join(out, "answers.txt"), "w") as f:
        f.write("\n".join(lines) + "\n")


def plain(runs, spots, a, b, day, t):
    """The earliest arrival with up to 0, 1 .. 5 rides (-1: none): each run of each day, over and
    over until nothing gets earlier."""
    far = 10 ** 6
    n = len(spots)
    walk = {}
    for i in range(n):
        for j in range(n):
            if i != j and spots[i][1] == spots[j][1] and abs(spots[i][0] - spots[j][0]) == 2:
                walk.setdefault(i, []).append((j, 5))  # 220 m, 5 minutes as mktransit.py counts
    today = []
    for off in (-1, 0, 1):
        s = "a" if (day + off) % 7 < 5 else "b"
        today += [[(q, x + off * 1440, y + off * 1440) for q, x, y in c] for sv, c in runs if sv == s]
    ready = [far] * n
    ready[a] = t
    for j, m in walk.get(a, ()):
        ready[j] = t + m
    rode = [far] * n
    out = [ready[b] if b != a else t]
    for _ in range(5):
        new = list(rode)
        for c in today:
            on = False
            for q, x, y in c:
                if on:
                    new[q] = min(new[q], x)
                on = on or y >= ready[q]
        rode = new
        ready = list(ready)
        for q in range(n):
            ready[q] = min(ready[q], rode[q] + 2)
            for j, m in walk.get(q, ()):
                ready[j] = min(ready[j], rode[q] + m)
        walked = min([rode[q] + m for q in range(n) for j, m in walk.get(q, ()) if j == b] + [far])
        out.append(min(out[-1], rode[b], walked))
    return [v if v < t + 1440 else -1 for v in out]


if __name__ == "__main__":
    os.makedirs(sys.argv[2], exist_ok=True)
    {"hedgely": hedgely, "random": tangle}[sys.argv[1]](sys.argv[2])
