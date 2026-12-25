from collections import Counter, defaultdict
from datetime import date as date_type
from html import escape
import json
from math import pi
from pathlib import Path
import tempfile

from config import DEFAULT_CONCESSION_THRESHOLD, MONTHS
from db.queries import get_all_periods, get_all_trips, get_lifetime_summary
from utils import get_current_cycle


COLORS = {
    "bus": "#22a06b",
    "train": "#d64545",
    "red": "#d64545",
    "blue": "#2f6fed",
    "amber": "#d88916",
    "grid": "#d7dde3",
    "muted": "#617080",
}


def _money(value):
    return f"${float(value or 0):.2f}"


def _format_date(value, short=False):
    if value is None:
        return "-"
    if hasattr(value, "strftime"):
        return value.strftime("%d %b" if short else "%d %b %Y")
    return str(value)


def _threshold_for_date(day, periods):
    for period in periods:
        if period["start_date"] <= day and (
            period["end_date"] is None or period["end_date"] >= day
        ):
            return float(period["threshold_amount"]), period.get("label")
    return DEFAULT_CONCESSION_THRESHOLD, None


def _load_rows():
    rows = get_all_trips()
    for index, row in enumerate(rows, 1):
        row["display_id"] = row.get("display_id") or index
        row["total_price"] = float(row["total_price"] or 0)
    return rows


def _metric(label, value, hint="", tone="", attrs=""):
    classes = "metric" + (f" metric-{tone}" if tone else "")
    attr_text = f" {attrs}" if attrs else ""
    return (
        f"<section class='{classes}'{attr_text}>"
        f"<div>{escape(label)}</div>"
        f"<strong>{escape(str(value))}</strong>"
        f"<span>{escape(hint)}</span>"
        "</section>"
    )


def _axis_label(x, y, text, anchor="middle"):
    return (
        f"<text x='{x:.1f}' y='{y:.1f}' text-anchor='{anchor}' "
        "class='axis-label'>"
        f"{escape(str(text))}</text>"
    )


def _monthly_chart(monthly):
    width, height = 920, 330
    left, right, top, bottom = 54, 18, 24, 58
    chart_w = width - left - right
    chart_h = height - top - bottom
    if not monthly:
        return "<p class='muted'>No monthly data.</p>"

    recent = monthly[-18:]
    max_value = max(
        max(item["total"], item["threshold"]) for item in recent
    ) or 1
    bar_gap = 8
    bar_w = max((chart_w - bar_gap * (len(recent) - 1)) / len(recent), 8)
    ticks = [0, max_value / 2, max_value]

    parts = [
        f"<svg class='chart' viewBox='0 0 {width} {height}' role='img'>",
        f"<rect x='0' y='0' width='{width}' height='{height}' fill='transparent'/>",
    ]
    for tick in ticks:
        y = top + chart_h - (tick / max_value) * chart_h
        parts.append(
            f"<line x1='{left}' y1='{y:.1f}' x2='{width - right}' "
            f"y2='{y:.1f}' class='grid-line'/>"
        )
        parts.append(_axis_label(left - 8, y + 4, _money(tick), "end"))

    threshold_points = []
    for index, item in enumerate(recent):
        x = left + index * (bar_w + bar_gap)
        total_h = (item["total"] / max_value) * chart_h
        y = top + chart_h - total_h
        color = COLORS["bus"] if item["covered"] else COLORS["red"]
        parts.append(
            f"<rect x='{x:.1f}' y='{y:.1f}' width='{bar_w:.1f}' "
            f"height='{total_h:.1f}' rx='4' fill='{color}'>"
            f"<title>{escape(item['label'])}: {_money(item['total'])}</title>"
            "</rect>"
        )
        threshold_y = top + chart_h - (item["threshold"] / max_value) * chart_h
        threshold_points.append((x + bar_w / 2, threshold_y))
        if index % 2 == 0 or len(recent) <= 10:
            parts.append(_axis_label(x + bar_w / 2, height - 24, item["short"]))

    if len(threshold_points) > 1:
        point_str = " ".join(f"{x:.1f},{y:.1f}" for x, y in threshold_points)
        parts.append(
            f"<polyline points='{point_str}' fill='none' "
            f"stroke='{COLORS['amber']}' stroke-width='3' stroke-dasharray='7 5'/>"
        )
    parts.append(
        f"<line x1='{left}' y1='{top + chart_h}' x2='{width - right}' "
        f"y2='{top + chart_h}' class='axis-line'/>"
    )
    parts.append("</svg>")
    return "\n".join(parts)


def _donut_chart(bus_count, train_count):
    total = bus_count + train_count
    if total <= 0:
        return "<p class='muted'>No transport split yet.</p>"

    radius = 72
    circumference = 2 * pi * radius
    bus_len = circumference * (bus_count / total)
    train_len = circumference - bus_len
    bus_pct = bus_count / total * 100
    train_pct = train_count / total * 100
    return f"""
<div class="donut-wrap">
  <svg class="donut" viewBox="0 0 220 220" role="img">
    <circle cx="110" cy="110" r="{radius}" fill="none" stroke="#edf1f5" stroke-width="34"/>
    <circle cx="110" cy="110" r="{radius}" fill="none" stroke="{COLORS['bus']}" stroke-width="34"
      stroke-dasharray="{bus_len:.2f} {circumference - bus_len:.2f}" stroke-dashoffset="{circumference / 4:.2f}"
      stroke-linecap="round"/>
    <circle cx="110" cy="110" r="{radius}" fill="none" stroke="{COLORS['red']}" stroke-width="34"
      stroke-dasharray="{train_len:.2f} {circumference - train_len:.2f}"
      stroke-dashoffset="{(circumference / 4) - bus_len:.2f}" stroke-linecap="round"/>
    <text x="110" y="104" text-anchor="middle" class="donut-total">{total}</text>
    <text x="110" y="126" text-anchor="middle" class="donut-caption">trips</text>
  </svg>
  <div class="legend">
    <div><span class="swatch bus-swatch"></span>Bus <strong>{bus_count}</strong> <em>{bus_pct:.1f}%</em></div>
    <div><span class="swatch train-swatch"></span>Train <strong>{train_count}</strong> <em>{train_pct:.1f}%</em></div>
  </div>
</div>
"""


def _daily_heatmap(daily_totals):
    """Return a GitHub-style, rolling-year spending grid.

    Each square has the raw spend in a data attribute so the browser can show an
    accessible, custom tooltip instead of relying only on a native SVG title.
    """
    if not daily_totals:
        return "<p class='muted'>No daily spending data yet.</p>"

    end_day = max(daily_totals)
    start_day = end_day.fromordinal(end_day.toordinal() - 364)
    # Begin at Sunday to keep the seven weekday rows aligned across every week.
    grid_start = start_day.fromordinal(start_day.toordinal() - ((start_day.weekday() + 1) % 7))
    values = [total for day, total in daily_totals.items() if start_day <= day <= end_day]
    max_value = max(values) if values else 1

    def level_for(total):
        if not total:
            return 0
        ratio = total / max_value
        if ratio <= .25:
            return 1
        if ratio <= .5:
            return 2
        if ratio <= .75:
            return 3
        return 4

    month_labels = []
    cells = []
    day = grid_start
    previous_month = None
    while day <= end_day:
        week = (day.toordinal() - grid_start.toordinal()) // 7
        if day.day <= 7 and day.month != previous_month:
            month_labels.append(
                f"<span style='grid-column:{week + 2}'>{escape(day.strftime('%b'))}</span>"
            )
            previous_month = day.month
        elif previous_month is None:
            previous_month = day.month

        if day >= start_day:
            total = daily_totals.get(day, 0)
            cells.append(
                "<button type='button' class='heatmap-cell level-{}' "
                "data-date='{}' data-spend='{}' aria-label='{}: {}'>"
                "<span class='sr-only'>{}: {}</span></button>".format(
                    level_for(total),
                    day.isoformat(),
                    _money(total),
                    escape(_format_date(day)),
                    _money(total),
                    escape(_format_date(day)),
                    _money(total),
                )
            )
        else:
            cells.append("<span class='heatmap-cell is-blank' aria-hidden='true'></span>")
        day = day.fromordinal(day.toordinal() + 1)

    return f"""
<div class='heatmap-wrap'>
  <div class='heatmap-months' aria-hidden='true'>{''.join(month_labels)}</div>
  <div class='heatmap-body'>
    <div class='heatmap-weekdays' aria-hidden='true'><span>Sun</span><span></span><span>Tue</span><span></span><span>Thu</span><span></span><span>Sat</span></div>
    <div class='heatmap-grid' role='grid' aria-label='Daily transit spending for the last 12 months'>{''.join(cells)}</div>
  </div>
  <div class='heatmap-footer'>
    <span>Less</span><i class='heatmap-cell level-0'></i><i class='heatmap-cell level-1'></i><i class='heatmap-cell level-2'></i><i class='heatmap-cell level-3'></i><i class='heatmap-cell level-4'></i><span>More</span>
  </div>
  <div class='heatmap-tooltip' role='status' aria-live='polite'></div>
</div>
"""


def _route_chart(routes):
    if not routes:
        return "<p class='muted'>No route data.</p>"
    max_count = max(route["count"] for route in routes) or 1
    rows = []
    for route in routes:
        width = max(route["count"] / max_count * 100, 3)
        color = COLORS["bus"] if route["mode"] == "Bus" else COLORS["red"]
        rows.append(
            "<div class='route-row'>"
            f"<div class='route-name'>{escape(route['route'])}</div>"
            "<div class='route-track'>"
            f"<div class='route-fill' style='width:{width:.2f}%; background:{color}'></div>"
            "</div>"
            f"<div class='route-value'>{escape(route['display'])}</div>"
            "</div>"
        )
    return "\n".join(rows)


def _rank_table(rows, columns, empty_text):
    if not rows:
        return f"<p class='muted'>{escape(empty_text)}</p>"

    header = "".join(f"<th>{escape(label)}</th>" for label, _ in columns)
    body = []
    for row in rows:
        body.append(
            "<tr>"
            + "".join(f"<td>{escape(str(formatter(row)))}</td>" for _, formatter in columns)
            + "</tr>"
        )
    return (
        "<table class='compact-table'>"
        f"<thead><tr>{header}</tr></thead>"
        f"<tbody>{''.join(body)}</tbody>"
        "</table>"
    )


def _highest_days_table(rows):
    if not rows:
        return "<p class='muted'>No day rankings yet.</p>"

    body = []
    for row in rows:
        detail_id = f"day-detail-{row['rank']}"
        body.append(
            f"<tr class='clickable-row' data-target='{detail_id}' tabindex='0'>"
            f"<td><span class='rank-pill'>{row['rank']}</span></td>"
            f"<td>{escape(_format_date(row['date']))}</td>"
            f"<td>{_money(row['total'])}</td>"
            f"<td>{row['trips']}</td>"
            f"<td>{row['bus']}</td>"
            f"<td>{row['train']}</td>"
            "<td><button class='row-toggle' type='button'>Details</button></td>"
            "</tr>"
        )
        trip_rows = []
        for trip in row["trip_rows"]:
            trip_rows.append(
                "<tr>"
                f"<td>#{trip['display_id']}</td>"
                f"<td><span class='mode {escape(str(trip['mode_of_transport']).lower())}'>{escape(str(trip['mode_of_transport']))}</span></td>"
                f"<td>{escape(str(trip['starting_location']))}</td>"
                f"<td>{escape(str(trip['ending_location']))}</td>"
                f"<td>{_money(trip['total_price'])}</td>"
                "</tr>"
            )
        body.append(
            f"<tr id='{detail_id}' class='detail-row'>"
            "<td colspan='7'>"
            "<div class='trip-breakdown'>"
            "<table>"
            "<thead><tr><th>ID</th><th>Mode</th><th>From</th><th>To</th><th>Fare</th></tr></thead>"
            f"<tbody>{''.join(trip_rows)}</tbody>"
            "</table>"
            "</div>"
            "</td>"
            "</tr>"
        )

    return (
        "<table class='compact-table interactive-table'>"
        "<thead><tr><th>Rank</th><th>Date</th><th>Spent</th><th>Trips</th><th>Bus</th><th>Train</th><th></th></tr></thead>"
        f"<tbody>{''.join(body)}</tbody>"
        "</table>"
    )


def _yoy_chart(yoy):
    width, height = 920, 330
    left, right, top, bottom = 54, 28, 24, 46
    chart_w = width - left - right
    chart_h = height - top - bottom
    if not yoy:
        return "<p class='muted'>No year-over-year data.</p>"

    max_value = max(
        total for month_totals in yoy.values() for total in month_totals.values()
    ) or 1
    palette = ["#2f6fed", "#22a06b", "#d64545", "#7c5cff", "#d88916", "#148a9c"]
    parts = [f"<svg class='chart' viewBox='0 0 {width} {height}' role='img'>"]
    for tick in [0, max_value / 2, max_value]:
        y = top + chart_h - (tick / max_value) * chart_h
        parts.append(
            f"<line x1='{left}' y1='{y:.1f}' x2='{width - right}' y2='{y:.1f}' class='grid-line'/>"
        )
        parts.append(_axis_label(left - 8, y + 4, _money(tick), "end"))
    for month in range(1, 13):
        x = left + ((month - 1) / 11) * chart_w
        if month in (1, 4, 7, 10, 12):
            parts.append(_axis_label(x, height - 18, MONTHS[month][:3]))

    legend = []
    for index, year in enumerate(sorted(yoy)):
        color = palette[index % len(palette)]
        points = []
        for month, total in sorted(yoy[year].items()):
            x = left + ((month - 1) / 11) * chart_w
            y = top + chart_h - (total / max_value) * chart_h
            points.append((x, y, month, total))
        if len(points) > 1:
            point_str = " ".join(f"{x:.1f},{y:.1f}" for x, y, _, _ in points)
            parts.append(
                f"<polyline points='{point_str}' fill='none' stroke='{color}' stroke-width='3'/>"
            )
        for x, y, month, total in points:
            parts.append(
                f"<circle cx='{x:.1f}' cy='{y:.1f}' r='4' fill='{color}'>"
                f"<title>{year} {MONTHS[month]}: {_money(total)}</title></circle>"
            )
        legend.append(
            f"<span><i style='background:{color}'></i>{year}</span>"
        )
    parts.append(
        f"<line x1='{left}' y1='{top + chart_h}' x2='{width - right}' y2='{top + chart_h}' class='axis-line'/>"
    )
    parts.append("</svg>")
    return "\n".join(parts) + f"<div class='line-legend'>{''.join(legend)}</div>"


def generate_dashboard_html(output_path=None):
    rows = _load_rows()
    periods = get_all_periods()
    lifetime = get_lifetime_summary()
    cycle_start, cycle_end, cycle_threshold, cycle_label = get_current_cycle()

    if output_path is None:
        output_path = Path(tempfile.gettempdir()) / "transit-tracker-dashboard.html"
    else:
        output_path = Path(output_path)

    if not rows:
        output_path.write_text(_empty_dashboard_html(), encoding="utf-8")
        return output_path

    cycle_rows = [
        row for row in rows
        if cycle_start <= row["date"] <= cycle_end
    ]
    cycle_total = sum(row["total_price"] for row in cycle_rows)
    cycle_diff = cycle_total - cycle_threshold
    cycle_pct = min((cycle_total / cycle_threshold) * 100, 100) if cycle_threshold else 0

    monthly_totals = defaultdict(float)
    daily_totals = defaultdict(float)
    daily_counts = defaultdict(int)
    daily_bus_counts = defaultdict(int)
    daily_train_counts = defaultdict(int)
    daily_trip_rows = defaultdict(list)
    route_counts = Counter()
    route_totals = defaultdict(float)
    yoy = defaultdict(dict)

    for row in rows:
        month_key = (row["date"].year, row["date"].month)
        route = f"{row['starting_location']} -> {row['ending_location']}"
        monthly_totals[month_key] += row["total_price"]
        daily_totals[row["date"]] += row["total_price"]
        daily_counts[row["date"]] += 1
        if row["mode_of_transport"] == "Bus":
            daily_bus_counts[row["date"]] += 1
        elif row["mode_of_transport"] == "Train":
            daily_train_counts[row["date"]] += 1
        daily_trip_rows[row["date"]].append(row)
        route_counts[(route, row["mode_of_transport"])] += 1
        route_totals[(route, row["mode_of_transport"])] += row["total_price"]

    monthly = []
    for year, month in sorted(monthly_totals):
        threshold, _ = _threshold_for_date(date_type(year, month, 1), periods)
        total = monthly_totals[(year, month)]
        yoy[year][month] = total
        monthly.append({
            "label": f"{MONTHS[month]} {year}",
            "short": f"{MONTHS[month][:3]} {str(year)[-2:]}",
            "total": total,
            "threshold": threshold,
            "covered": total >= threshold,
        })

    months_tracked = len(monthly)
    covered_months = [month for month in monthly if month["covered"]]
    total_saved = sum(month["total"] - month["threshold"] for month in covered_months)
    total_spent = float(lifetime["total_spent"] or 0)
    avg_per_month = total_spent / months_tracked if months_tracked else 0

    routes = []
    for (route, mode), count in route_counts.most_common(10):
        avg_fare = route_totals[(route, mode)] / count if count else 0
        routes.append({
            "route": route,
            "mode": mode,
            "count": count,
            "display": f"{count} trips, avg {_money(avg_fare)}",
        })

    highest_days = []
    for rank, (day, total) in enumerate(
        sorted(
            daily_totals.items(),
            key=lambda item: (item[1], daily_counts[item[0]], item[0]),
            reverse=True,
        )[:10],
        1,
    ):
        highest_days.append({
            "rank": rank,
            "date": day,
            "total": total,
            "trips": daily_counts[day],
            "bus": daily_bus_counts[day],
            "train": daily_train_counts[day],
            "trip_rows": [
                row for row in rows
                if row["date"] == day
            ],
        })

    def mode_route_rankings(mode):
        ranked = []
        mode_routes = [
            ((route, route_mode), count)
            for (route, route_mode), count in route_counts.items()
            if route_mode == mode
        ]
        mode_routes.sort(
            key=lambda item: (
                item[1],
                route_totals[item[0]],
                item[0][0],
            ),
            reverse=True,
        )
        for (route, route_mode), count in mode_routes[:5]:
            total = route_totals[(route, route_mode)]
            ranked.append({
                "route": route,
                "trips": count,
                "total": total,
                "average": total / count if count else 0,
            })
        return ranked

    expensive_routes = []
    for (route, mode), count in sorted(
        route_counts.items(),
        key=lambda item: (
            route_totals[item[0]] / item[1] if item[1] else 0,
            route_totals[item[0]],
            item[1],
        ),
        reverse=True,
    )[:5]:
        total = route_totals[(route, mode)]
        expensive_routes.append({
            "route": route,
            "mode": mode,
            "trips": count,
            "total": total,
            "average": total / count if count else 0,
        })

    bus_routes = mode_route_rankings("Bus")
    train_routes = mode_route_rankings("Train")
    top_day = highest_days[0] if highest_days else None
    top_bus = bus_routes[0] if bus_routes else None
    top_train = train_routes[0] if train_routes else None
    top_expensive = expensive_routes[0] if expensive_routes else None

    total_trips = int(lifetime["total_trips"] or 0)
    bus_count = int(lifetime["bus_count"] or 0)
    train_count = int(lifetime["train_count"] or 0)

    # Keep the dashboard self-contained: the browser can drill into a day
    # without another database call or a front-end server.
    daily_drilldown = {
        day.isoformat(): {
            "date": _format_date(day),
            "total": _money(daily_totals[day]),
            "trips": daily_counts[day],
            "bus": daily_bus_counts[day],
            "train": daily_train_counts[day],
            "journeys": [
                {
                    "mode": row["mode_of_transport"],
                    "from": row["starting_location"],
                    "to": row["ending_location"],
                    "fare": _money(row["total_price"]),
                }
                for row in daily_trip_rows[day]
            ],
        }
        for day in daily_totals
    }
    daily_drilldown_json = json.dumps(daily_drilldown).replace("<", "\\u003c")

    recent_rows = "\n".join(
        "<tr>"
        f"<td>#{row['display_id']}</td>"
        f"<td>{escape(_format_date(row['date']))}</td>"
        f"<td><span class='mode {escape(str(row['mode_of_transport']).lower())}'>{escape(str(row['mode_of_transport']))}</span></td>"
        f"<td>{escape(str(row['starting_location']))}</td>"
        f"<td>{escape(str(row['ending_location']))}</td>"
        f"<td>{_money(row['total_price'])}</td>"
        "</tr>"
        for row in list(reversed(rows))[:30]
    )

    threshold_lines = []
    for period in sorted(periods, key=lambda p: p["start_date"]):
        end = _format_date(period["end_date"]) if period["end_date"] else "now"
        label = f" ({period['label']})" if period.get("label") else ""
        threshold_lines.append(
            f"{_money(period['threshold_amount'])} from {_format_date(period['start_date'])} to {end}{label}"
        )

    html = f"""<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Transit Tracker Dashboard</title>
  <style>
    :root {{
      --ink: #1f2937;
      --muted: #718096;
      --line: #e6ebf0;
      --bg: #f8fafc;
      --panel: #ffffff;
      --green: {COLORS['bus']};
      --red: {COLORS['red']};
      --blue: {COLORS['blue']};
      --amber: {COLORS['amber']};
    }}
    * {{ box-sizing: border-box; }}
    body {{
      margin: 0;
      color: var(--ink);
      background: var(--bg);
      font: 14px/1.45 Inter, "Segoe UI", Arial, sans-serif;
    }}
    main {{ width: min(1440px, calc(100% - 32px)); margin: 24px auto 48px; }}
    header {{
      display: flex;
      align-items: end;
      justify-content: space-between;
      gap: 16px;
      margin-bottom: 18px;
    }}
    h1 {{ margin: 0; font-size: 25px; letter-spacing: -.035em; }}
    h2 {{ margin: 0 0 13px; font-size: 15px; letter-spacing: -.01em; }}
    .muted {{ color: var(--muted); }}
    .grid {{ display: grid; gap: 12px; }}
    .metrics {{ grid-template-columns: repeat(5, minmax(0, 1fr)); margin-bottom: 16px; }}
    .two {{ grid-template-columns: minmax(0, 1.35fr) minmax(360px, .8fr); }}
    .equal {{ grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }}
    .spending-overview {{ grid-template-columns: minmax(0, 1.2fr) minmax(0, .8fr); align-items: stretch; }}
    .spending-overview > .panel {{ height: 100%; }}
    .panel, .metric {{
      background: var(--panel);
      border: 1px solid var(--line);
      border-radius: 12px;
      padding: 16px;
      box-shadow: 0 1px 2px rgba(23, 32, 42, .025);
    }}
    .metric div {{ color: var(--muted); font-size: 12px; text-transform: uppercase; }}
    .metric strong {{ display: block; margin-top: 4px; font-size: 21px; letter-spacing: -.025em; }}
    .metric span {{ display: block; min-height: 18px; color: var(--muted); }}
    .metric[data-target] {{
      cursor: pointer;
      transition: transform .12s ease, box-shadow .12s ease;
    }}
    .metric[data-target]:hover {{
      transform: translateY(-1px);
      box-shadow: 0 6px 16px rgba(23, 32, 42, .08);
    }}
    .metric-blue {{ border-color: #b9cdf7; background: #f0f5ff; }}
    .metric-green {{ border-color: #aedfcb; background: #effaf5; }}
    .metric-red {{ border-color: #f1b8b8; background: #fff3f3; }}
    .metric-amber {{ border-color: #f0d19a; background: #fff8ea; }}
    .metric-purple {{ border-color: #c9c0ff; background: #f6f3ff; }}
    .metric-teal {{ border-color: #a9dbe2; background: #eefbfc; }}
    .metric-blue strong {{ color: var(--blue); }}
    .metric-green strong {{ color: var(--green); }}
    .metric-red strong {{ color: var(--red); }}
    .metric-amber strong {{ color: var(--amber); }}
    .metric-purple strong {{ color: #6b55d8; }}
    .metric-teal strong {{ color: #148a9c; }}
    .progress {{ height: 8px; background: #e8edf2; border-radius: 999px; overflow: hidden; }}
    .progress > div {{ height: 100%; background: var(--blue); width: {cycle_pct:.2f}%; }}
    .chart {{ display: block; width: 100%; height: auto; min-height: 240px; }}
    .grid-line {{ stroke: var(--line); stroke-width: 1; }}
    .axis-line {{ stroke: #aeb8c2; stroke-width: 1; }}
    .axis-label {{ fill: var(--muted); font-size: 12px; }}
    .donut-wrap {{
      display: grid;
      grid-template-columns: 220px 1fr;
      align-items: center;
      gap: 10px;
    }}
    .donut {{ width: 220px; height: 220px; }}
    .donut-total {{ font-size: 34px; font-weight: 700; fill: var(--ink); }}
    .donut-caption {{ font-size: 13px; fill: var(--muted); }}
    .legend div {{ margin: 9px 0; }}
    .legend em {{ color: var(--muted); font-style: normal; margin-left: 6px; }}
    .swatch {{ display: inline-block; width: 10px; height: 10px; border-radius: 2px; margin-right: 8px; }}
    .bus-swatch {{ background: var(--green); }}
    .train-swatch {{ background: var(--red); }}
    .route-row {{
      display: grid;
      grid-template-columns: minmax(160px, 1.1fr) minmax(120px, 1.8fr) minmax(120px, .9fr);
      gap: 10px;
      align-items: center;
      margin: 10px 0;
    }}
    .route-name, .route-value {{ overflow-wrap: anywhere; }}
    .route-value {{ color: var(--muted); text-align: right; }}
    .route-track {{ height: 13px; background: #edf1f5; border-radius: 999px; overflow: hidden; }}
    .route-fill {{ height: 100%; border-radius: 999px; }}
    .heatmap-wrap {{ position: relative; overflow-x: auto; padding: 2px 0 8px; }}
    .heatmap-months {{ display: grid; grid-template-columns: repeat(54, 11px); column-gap: 3px; margin-left: 36px; height: 18px; min-width: 760px; color: var(--muted); font-size: 11px; }}
    .heatmap-body {{ display: flex; gap: 8px; min-width: 760px; }}
    .heatmap-weekdays {{ display: grid; grid-template-rows: repeat(7, 11px); row-gap: 3px; width: 28px; color: var(--muted); font-size: 10px; line-height: 11px; }}
    .heatmap-grid {{ display: grid; grid-template-rows: repeat(7, 11px); grid-auto-flow: column; grid-auto-columns: 11px; gap: 3px; }}
    .heatmap-cell {{ display: block; width: 11px; height: 11px; border: 0; border-radius: 3px; padding: 0; background: #edf1f5; cursor: pointer; }}
    .heatmap-cell:hover, .heatmap-cell:focus-visible {{ outline: 2px solid var(--blue); outline-offset: 2px; transform: scale(1.12); }}
    .heatmap-cell.is-blank {{ visibility: hidden; cursor: default; }}
    .heatmap-cell.level-0 {{ background: #edf1f5; }}
    .heatmap-cell.level-1 {{ background: #cfe3fc; }}
    .heatmap-cell.level-2 {{ background: #91bdf4; }}
    .heatmap-cell.level-3 {{ background: #4f8fe7; }}
    .heatmap-cell.level-4 {{ background: #2167bf; }}
    .heatmap-footer {{ display: flex; align-items: center; justify-content: flex-end; gap: 4px; min-width: 760px; margin-top: 12px; color: var(--muted); font-size: 11px; }}
    .heatmap-footer .heatmap-cell {{ cursor: default; }}
    .heatmap-tooltip {{ position: fixed; z-index: 5; display: none; max-width: 220px; padding: 7px 9px; border-radius: 7px; background: #17202a; color: #fff; font-size: 12px; box-shadow: 0 8px 20px rgba(23,32,42,.18); pointer-events: none; }}
    .heatmap-tooltip.is-visible {{ display: block; }}
    .heatmap-cell.is-selected {{ outline: 2px solid var(--ink); outline-offset: 2px; transform: scale(1.12); }}
    .day-inspector {{ margin-top: 16px; padding: 16px; border: 1px solid #dce8f7; border-radius: 12px; background: #f8fbff; }}
    .day-inspector-heading {{ display: flex; align-items: baseline; justify-content: space-between; gap: 12px; margin-bottom: 10px; }}
    .day-inspector-heading h3 {{ margin: 0; font-size: 14px; }}
    .day-summary {{ display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 12px; }}
    .day-summary span {{ padding: 4px 8px; border-radius: 999px; background: #e8f1ff; color: #315c98; font-size: 12px; }}
    .day-inspector table {{ background: #fff; font-size: 13px; }}
    .day-empty {{ margin: 0; color: var(--muted); }}
    .sr-only {{ position: absolute; width: 1px; height: 1px; padding: 0; margin: -1px; overflow: hidden; clip: rect(0,0,0,0); white-space: nowrap; border: 0; }}
    .line-legend {{ display: flex; flex-wrap: wrap; gap: 12px; color: var(--muted); }}
    .line-legend i {{ display: inline-block; width: 18px; height: 3px; margin-right: 6px; vertical-align: middle; }}
    table {{ width: 100%; border-collapse: collapse; }}
    th, td {{ border-bottom: 1px solid var(--line); padding: 9px 8px; text-align: left; vertical-align: top; }}
    th {{ color: var(--muted); font-size: 12px; text-transform: uppercase; }}
    tr:last-child td {{ border-bottom: 0; }}
    .mode {{ display: inline-block; min-width: 48px; padding: 2px 7px; border-radius: 999px; color: #fff; text-align: center; font-size: 12px; }}
    .mode.bus {{ background: var(--green); }}
    .mode.train {{ background: var(--red); }}
    .compact-table th, .compact-table td {{ padding: 8px 6px; }}
    .insights-panel {{
      border-top: 5px solid var(--blue);
      background: linear-gradient(180deg, #ffffff 0%, #f8fbff 100%);
    }}
    .insights-panel .compact-table thead {{
      background: #edf4ff;
    }}
    .insights-panel .compact-table tbody tr:nth-child(even) {{
      background: rgba(47, 111, 237, .035);
    }}
    .insight-note {{
      margin: -4px 0 14px;
      color: var(--muted);
    }}
    .clickable-row {{
      cursor: pointer;
      transition: background .12s ease;
    }}
    .clickable-row:hover, .clickable-row.is-open {{
      background: #eaf2ff;
    }}
    .rank-pill {{
      display: inline-grid;
      place-items: center;
      min-width: 24px;
      height: 24px;
      border-radius: 999px;
      background: var(--blue);
      color: #fff;
      font-weight: 700;
      font-size: 12px;
    }}
    .row-toggle {{
      border: 1px solid #b9cdf7;
      background: #f0f5ff;
      color: var(--blue);
      border-radius: 6px;
      padding: 4px 8px;
      font: inherit;
      cursor: pointer;
    }}
    .detail-row {{
      display: none;
      background: #f8fbff;
    }}
    .detail-row.is-open {{
      display: table-row;
    }}
    .detail-row > td {{
      padding: 0;
    }}
    .trip-breakdown {{
      padding: 12px 14px 14px;
      border-left: 4px solid var(--blue);
    }}
    .trip-breakdown table {{
      background: #fff;
    }}
    .spaced-heading {{ margin-top: 18px; }}
    section {{ margin-top: 16px; }}
    @media (max-width: 900px) {{
      .metrics, .two, .equal, .spending-overview {{ grid-template-columns: 1fr; }}
      header {{ display: block; }}
      .donut-wrap {{ grid-template-columns: 1fr; }}
      .route-row {{ grid-template-columns: 1fr; }}
      .route-value {{ text-align: left; }}
    }}
  </style>
</head>
<body>
<main>
  <header>
    <div>
      <h1>Ez-Track</h1>
      <div class="muted">Generated {_format_date(date_type.today())}</div>
    </div>
    <div class="muted">Tracking {_format_date(lifetime['first_trip'])} to {_format_date(lifetime['last_trip'])}</div>
  </header>

  <section class="panel">
    <h2>Current Cycle: {_format_date(cycle_start)} to {_format_date(cycle_end)}{f" ({escape(cycle_label)})" if cycle_label else ""}</h2>
    <div class="grid metrics">
      {_metric("Cycle Total", _money(cycle_total))}
      {_metric(f"vs {_money(cycle_threshold)} target", f"{cycle_diff:+.2f}")}
      {_metric("Cycle Trips", len(cycle_rows))}
      {_metric("Bus Trips", sum(1 for r in cycle_rows if r["mode_of_transport"] == "Bus"))}
      {_metric("Train Trips", sum(1 for r in cycle_rows if r["mode_of_transport"] == "Train"))}
    </div>
    <div class="progress"><div></div></div>
    <p class="muted">{_money(cycle_total)} / {_money(cycle_threshold)}</p>
  </section>

  <section class="grid metrics">
    {_metric("Total Spent", _money(total_spent))}
    {_metric("Total Saved", _money(total_saved))}
    {_metric("Months Covered", f"{len(covered_months)} / {months_tracked}")}
    {_metric("Total Trips", total_trips)}
    {_metric("Avg per Month", _money(avg_per_month))}
  </section>

  <section class="grid two">
    <div class="panel">
      <h2>Monthly Spending</h2>
      {_monthly_chart(monthly)}
      <p class="muted">Green bars met the active threshold. Red bars were below it. Dashed amber line is the threshold.</p>
    </div>
    <div class="panel">
      <h2>Bus vs Train</h2>
      {_donut_chart(bus_count, train_count)}
    </div>
  </section>

  <section class="grid spending-overview">
    <div class="panel">
      <h2>Daily spending</h2>
      <p class="insight-note">Your rolling 12 months. Hover for the amount; click a day to drill into its journeys.</p>
      {_daily_heatmap(daily_totals)}
    </div>
    <div class="panel">
      <h2>Top Routes</h2>
      {_route_chart(routes)}
    </div>
  </section>

  <section class="panel day-inspector" id="day-inspector" aria-live="polite">
    <div class="day-inspector-heading"><h3>Date insight</h3><span class="muted">Select a day above</span></div>
    <p class="day-empty">Choose any square to view its spending and individual trips.</p>
  </section>

  <section class="panel insights-panel">
    <h2>More Insights</h2>
    <p class="insight-note">Days travelled counts unique dates with at least one logged trip. Most expensive route is ranked by average fare.</p>
    <div class="grid metrics">
      {_metric("Highest Spend Day", _money(top_day["total"]) if top_day else "-", _format_date(top_day["date"]) if top_day else "", "blue", "data-target='day-detail-1' tabindex='0' role='button'")}
      {_metric("Most Common Bus Route", f"{top_bus['trips']} trips" if top_bus else "-", top_bus["route"] if top_bus else "", "green")}
      {_metric("Most Common Train Route", f"{top_train['trips']} trips" if top_train else "-", top_train["route"] if top_train else "", "red")}
      {_metric("Most Expensive Route", _money(top_expensive["average"]) if top_expensive else "-", f"{top_expensive['mode']} avg fare" if top_expensive else "", "teal")}
      {_metric("Avg Travel-Day Spend", _money(total_spent / len(daily_totals)) if daily_totals else "-", "Across days with trips", "amber")}
      {_metric("Days Travelled", len(daily_totals), "Unique dates with trips", "purple")}
    </div>
    <div class="grid equal">
      <div>
        <h2>Highest Spend Days</h2>
        {_highest_days_table(highest_days)}
      </div>
      <div>
        <h2>Most Common Bus Routes</h2>
        {_rank_table(bus_routes, [
            ("Route", lambda row: row["route"]),
            ("Trips", lambda row: row["trips"]),
            ("Total", lambda row: _money(row["total"])),
            ("Avg", lambda row: _money(row["average"])),
        ], "No bus route data.")}
        <h2 class="spaced-heading">Most Common Train Routes</h2>
        {_rank_table(train_routes, [
            ("Route", lambda row: row["route"]),
            ("Trips", lambda row: row["trips"]),
            ("Total", lambda row: _money(row["total"])),
            ("Avg", lambda row: _money(row["average"])),
        ], "No train route data.")}
        <h2 class="spaced-heading">Most Expensive Routes</h2>
        {_rank_table(expensive_routes, [
            ("Route", lambda row: row["route"]),
            ("Mode", lambda row: row["mode"]),
            ("Avg", lambda row: _money(row["average"])),
            ("Trips", lambda row: row["trips"]),
            ("Total", lambda row: _money(row["total"])),
        ], "No route cost data.")}
      </div>
    </div>
  </section>

  <section class="panel">
    <h2>Year-over-Year Monthly Spending</h2>
    {_yoy_chart(yoy)}
  </section>

  <section class="panel">
    <h2>Recent Trips</h2>
    <table>
      <thead><tr><th>ID</th><th>Date</th><th>Mode</th><th>From</th><th>To</th><th>Price</th></tr></thead>
      <tbody>{recent_rows}</tbody>
    </table>
  </section>

  <section class="panel">
    <h2>Concession Thresholds</h2>
    <p class="muted">{escape(" | ".join(threshold_lines))}</p>
  </section>
</main>
<script id="daily-drilldown-data" type="application/json">{daily_drilldown_json}</script>
<script>
  function toggleDetail(trigger) {{
    const targetId = trigger.dataset.target;
    if (!targetId) return;
    const detail = document.getElementById(targetId);
    if (!detail) return;
    const isOpen = detail.classList.toggle("is-open");
    document
      .querySelectorAll(`[data-target="${{targetId}}"]`)
      .forEach((item) => item.classList.toggle("is-open", isOpen));
  }}

  document.querySelectorAll("[data-target]").forEach((trigger) => {{
    trigger.addEventListener("click", (event) => {{
      if (event.target.closest("button")) {{
        event.preventDefault();
      }}
      toggleDetail(trigger);
    }});
    trigger.addEventListener("keydown", (event) => {{
      if (event.key === "Enter" || event.key === " ") {{
        event.preventDefault();
        toggleDetail(trigger);
      }}
    }});
  }});

  const heatmapTooltip = document.querySelector(".heatmap-tooltip");
  const dailyDrilldown = JSON.parse(document.querySelector("#daily-drilldown-data").textContent);
  const dayInspector = document.querySelector("#day-inspector");
  const escapeHtml = (value) => String(value).replace(/[&<>\"']/g, (character) => (
    {{ "&": "&amp;", "<": "&lt;", ">": "&gt;", '\"': "&quot;", "'": "&#039;" }}[character]
  ));

  function showDayDetail(cell) {{
    document.querySelectorAll(".heatmap-cell.is-selected").forEach((item) => item.classList.remove("is-selected"));
    cell.classList.add("is-selected");
    const detail = dailyDrilldown[cell.dataset.date];
    if (!detail) {{
      dayInspector.innerHTML = `<div class="day-inspector-heading"><h3>${{cell.dataset.date}}</h3><span class="muted">No travel logged</span></div><p class="day-empty">No transit spending was recorded on this day.</p>`;
      return;
    }}
    const journeys = detail.journeys.map((journey) => `
      <tr><td><span class="mode ${{escapeHtml(journey.mode).toLowerCase()}}">${{escapeHtml(journey.mode)}}</span></td><td>${{escapeHtml(journey.from)}}</td><td>${{escapeHtml(journey.to)}}</td><td>${{escapeHtml(journey.fare)}}</td></tr>`).join("");
    dayInspector.innerHTML = `
      <div class="day-inspector-heading"><h3>${{escapeHtml(detail.date)}}</h3><strong>${{escapeHtml(detail.total)}}</strong></div>
      <div class="day-summary"><span>${{detail.trips}} trip${{detail.trips === 1 ? "" : "s"}}</span><span>${{detail.bus}} bus</span><span>${{detail.train}} train</span></div>
      <table><thead><tr><th>Mode</th><th>From</th><th>To</th><th>Fare</th></tr></thead><tbody>${{journeys}}</tbody></table>`;
  }}

  document.querySelectorAll(".heatmap-cell[data-date]").forEach((cell) => {{
    const showTooltip = () => {{
      heatmapTooltip.textContent = `${{cell.dataset.spend}} spent on ${{cell.dataset.date}}`;
      const rect = cell.getBoundingClientRect();
      heatmapTooltip.style.left = `${{Math.min(rect.left, window.innerWidth - 225)}}px`;
      heatmapTooltip.style.top = `${{Math.max(8, rect.top - 38)}}px`;
      heatmapTooltip.classList.add("is-visible");
    }};
    const hideTooltip = () => heatmapTooltip.classList.remove("is-visible");
    cell.addEventListener("mouseenter", showTooltip);
    cell.addEventListener("mouseleave", hideTooltip);
    cell.addEventListener("focus", showTooltip);
    cell.addEventListener("blur", hideTooltip);
    cell.addEventListener("click", () => showDayDetail(cell));
  }});
</script>
</body>
</html>
"""
    output_path.write_text(html, encoding="utf-8")
    return output_path


def _empty_dashboard_html():
    return """<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Transit Tracker Dashboard</title></head>
<body style="font-family: Segoe UI, Arial, sans-serif; margin: 40px;">
<h1>Transit Tracker Dashboard</h1>
<p>No trip data found. Log some trips first.</p>
</body>
</html>
"""
