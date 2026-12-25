from datetime import datetime

from db.queries import (
    get_days_with_trips, get_trips_with_ids_by_date, get_all_locations,
    apply_day_changes, apply_day_resequence,
)
from utils import (
    clear, header, draw_table, format_date_display, confirm_prompt,
    find_similar_location, check_escape,
)
from views.log_day import _add_trip


def edit_day():
    clear()
    header()
    print("\tEdit a Full Day")
    print("-" * 40)

    days = get_days_with_trips(15)
    if not days:
        input("\n\tNo trips logged yet. Press Enter to go back...")
        return

    rows = [
        [str(i), format_date_display(d["date"]), str(d["trip_count"]), f"${float(d['total_price']):.2f}"]
        for i, d in enumerate(days, 1)
    ]
    print()
    draw_table(["#", "Date", "Trips", "Total Price"], rows)
    print("\n\tEnter a row number, or type a date (DD-MM-YYYY) for an older day.")
    choice = check_escape(input("\tChoice (or press Enter to go back): ").strip())
    if choice == "":
        return

    if choice.isdigit() and 1 <= int(choice) <= len(days):
        trip_date = str(days[int(choice) - 1]["date"])
    else:
        try:
            trip_date = datetime.strptime(choice, "%d-%m-%Y").strftime("%Y-%m-%d")
        except ValueError:
            print("\n\tInvalid choice.")
            input("\tPress Enter to go back...")
            return

    original = get_trips_with_ids_by_date(trip_date)
    if not original:
        print(f"\n\tNo trips found on {format_date_display(trip_date)}.")
        input("\tPress Enter to go back...")
        return

    # Working list: id is None for newly added trips.
    trips = [
        {
            "id": r["id"],
            "mode": r["mode_of_transport"],
            "origin": r["starting_location"],
            "dest": r["ending_location"],
            "price": float(r["total_price"]),
        }
        for r in original
    ]
    locations = get_all_locations()

    while True:
        _show_day(trip_date, trips, "Edit Day")
        print()
        print("\t[A] Add Trip\t[M] Modify Trip\t[D] Delete Trip\t[S] Save\t[C] Cancel")
        print()
        action = check_escape(input("\tChoice: ").strip().upper())

        if action == "A":
            new = _add_trip(locations)
            if new:
                pos = _ask_position(len(trips))
                trips.insert(pos, {"id": None, "mode": new[0], "origin": new[1], "dest": new[2], "price": new[3]})
                locations = get_all_locations()
            else:
                input("\tPress Enter to continue...")

        elif action == "M":
            idx = _pick_row(trips, "modify")
            if idx is not None:
                _edit_row(trips[idx], locations)

        elif action == "D":
            idx = _pick_row(trips, "delete")
            if idx is not None:
                removed = trips.pop(idx)
                print(f"\n\tRemoved: {removed['mode']} | {removed['origin']} -> {removed['dest']}")
                input("\tPress Enter to continue...")

        elif action == "S":
            if _save(trip_date, original, trips):
                return

        elif action == "C":
            if _has_changes(original, trips):
                if confirm_prompt("\tDiscard all changes? (yes/no): "):
                    return
            else:
                return


def _show_day(trip_date, trips, title):
    clear()
    header()
    print(f"\t{title} - {format_date_display(trip_date)}")
    print("-" * 40)
    print()
    rows = [
        [str(i), t["mode"], t["origin"], t["dest"], f"${t['price']:.2f}", "new" if t["id"] is None else ""]
        for i, t in enumerate(trips, 1)
    ]
    draw_table(["#", "Mode of Transport", "Starting Location", "Ending Location", "Total Price", ""], rows)
    print(f"\n\tRunning Total: ${sum(t['price'] for t in trips):.2f}")


def _ask_position(count):
    """Return a 0-based list index. Enter = end of the day."""
    while True:
        value = check_escape(input(f"	Insert at position 1-{count + 1} [Enter = end]: ").strip())
        if value == "":
            return count
        if value.isdigit() and 1 <= int(value) <= count + 1:
            return int(value) - 1
        print(f"	Please enter a number from 1 to {count + 1}.")


def _needs_resequence(trips):
    """True if a new trip sits before an existing one (insert in the middle)."""
    seen_new = False
    for t in trips:
        if t["id"] is None:
            seen_new = True
        elif seen_new:
            return True
    return False


def _pick_row(trips, verb):
    if not trips:
        input(f"\n\tNo trips to {verb}. Press Enter to continue...")
        return None
    value = check_escape(input(f"\n\tRow # to {verb} (or press Enter to cancel): ").strip())
    if value == "":
        return None
    if value.isdigit() and 1 <= int(value) <= len(trips):
        return int(value) - 1
    input("\tInvalid row number. Press Enter to continue...")
    return None


def _prompt_location(label, current, locations):
    """Enter keeps current. Returns the new value, or None if the user backs out."""
    value = check_escape(input(f"\t{label} [{current}]: ").strip())
    if value == "" or value == current:
        return current
    if value not in locations:
        similar = find_similar_location(value, locations)
        if similar:
            if confirm_prompt(f"\tDid you mean '{similar}'? (yes/no): "):
                return similar
            if not confirm_prompt(f"\tSave '{value}' as a new location? (yes/no): "):
                return None
        elif not confirm_prompt(f"\t'{value}' is a new location. Save it? (yes/no): "):
            return None
    return value


def _edit_row(trip, locations):
    print("\n\tPress Enter to keep the current value.\n")

    while True:
        m = check_escape(input(f"\tMode of Transport (bus/train) [{trip['mode']}]: ").strip().lower())
        if m == "":
            mode = trip["mode"]
            break
        if m in ("bus", "b"):
            mode = "Bus"
            break
        if m in ("train", "t"):
            mode = "Train"
            break
        print("\tPlease enter bus or train.")

    origin = _prompt_location("Starting Location", trip["origin"], locations)
    if origin is None:
        input("\tEdit cancelled. Press Enter to continue...")
        return
    dest = _prompt_location("Ending Location", trip["dest"], locations)
    if dest is None:
        input("\tEdit cancelled. Press Enter to continue...")
        return

    while True:
        f = check_escape(input(f"\tFare ($) [{trip['price']:.2f}]: ").strip())
        if f == "":
            price = trip["price"]
            break
        try:
            price = float(f)
            if price < 0:
                print("\tFare cannot be negative.")
                continue
            break
        except ValueError:
            print("\tPlease enter a valid amount.")

    trip.update(mode=mode, origin=origin, dest=dest, price=price)


def _diff(original, trips):
    orig_by_id = {r["id"]: r for r in original}
    updates, inserts = [], []
    for t in trips:
        if t["id"] is None:
            inserts.append((t["mode"], t["origin"], t["dest"], t["price"]))
            continue
        o = orig_by_id[t["id"]]
        if (t["mode"], t["origin"], t["dest"], round(t["price"], 2)) != (
            o["mode_of_transport"], o["starting_location"], o["ending_location"],
            round(float(o["total_price"]), 2),
        ):
            updates.append((t["id"], t["mode"], t["origin"], t["dest"], t["price"]))
    kept = {t["id"] for t in trips if t["id"] is not None}
    deletes = [r["id"] for r in original if r["id"] not in kept]
    return updates, deletes, inserts


def _has_changes(original, trips):
    return any(_diff(original, trips))


def _save(trip_date, original, trips):
    updates, deletes, inserts = _diff(original, trips)
    if not (updates or deletes or inserts):
        input("\n\tNo changes to save. Press Enter to continue...")
        return False

    _show_day(trip_date, trips, "Confirm Changes")
    print(f"\n\t{len(updates)} updated | {len(inserts)} added | {len(deletes)} deleted")
    if not trips:
        print("\n\tAll trips are removed - this day will no longer exist.")
    print()

    if not confirm_prompt("\tSave changes? (yes/no): "):
        input("\tNot saved. Press Enter to continue editing...")
        return False

    if _needs_resequence(trips):
        final = [(t["id"], t["mode"], t["origin"], t["dest"], t["price"]) for t in trips]
        apply_day_resequence(trip_date, deletes, final)
    else:
        apply_day_changes(trip_date, updates, deletes, inserts)
    print(f"\n\tSaved changes for {format_date_display(trip_date)}.")
    input("\tPress Enter to go back...")
    return True
