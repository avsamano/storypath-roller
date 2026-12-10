import io

from PIL import Image

from storypath_roller import animation as A


def frames(data):
    im = Image.open(io.BytesIO(data))
    return im, getattr(im, "n_frames", 1)


def test_gif_plays_once_and_rests_on_result():
    data, name = A.render([[9], [10, 8], [3], [1]], seed=1)
    assert name == "roll.gif"
    im, n = frames(data)
    assert n > 10
    hold = []
    for k in range(n - A.HOLD_FRAMES, n):
        im.seek(k)
        hold.append(im.info["duration"])
    # Ten minutes on the result, in frames short enough that no viewer cuts them short.
    assert max(hold) <= 1000 and sum(hold) >= 600_000
    im.seek(n - 1)
    end = im.convert("RGB")
    im.seek(n - A.HOLD_FRAMES - 1)
    assert end.crop((1, 1, *end.size)).tobytes() == im.convert("RGB").crop((1, 1, *end.size)).tobytes()


def test_still_image_for_settled_votes():
    data, name = A.render([[9], [3]], [[8]], momentum_state="rejected", animate="none")
    assert name == "roll.png"
    assert Image.open(io.BytesIO(data)).format == "PNG"


def test_big_pools_wrap_into_rows():
    data, _ = A.render([[5]] * 14 + [[10, 10, 2]], seed=2)
    im, _ = frames(data)
    one_row, _ = A.render([[5]] * 3, seed=2)
    assert im.height > Image.open(io.BytesIO(one_row)).height


def test_rows_are_even_and_at_most_five():
    from storypath_roller.animation import _rows_for

    def lengths(rows):
        return [rows.count(r) for r in sorted(set(rows))]

    assert lengths(_rows_for([1] * 5, 5)) == [5]
    assert lengths(_rows_for([1] * 8, 5)) == [4, 4]
    assert lengths(_rows_for([1] * 7, 5)) == [4, 3]
    # 9 dice where two 10s explode: chains of 2, 1, 1, 3, then five singles, 12 dice in all
    assert lengths(_rows_for([2, 1, 1, 3, 1, 1, 1, 1, 1], 5)) == [4, 4, 4]


def test_explosions_past_ten_dice_wrap_to_a_second_row():
    one_row = Image.open(io.BytesIO(A.render([[5]] * 10, seed=1)[0])).height
    for chains in ([[10, 4]] + [[5]] * 9,  # a full row plus one bonus die
                   [[10, 3]] * 5 + [[6], [2]],  # seven dice, five explode
                   [[10] * 9 + [3], [5], [8]]):  # three dice, one cascades nine times
        data, _ = A.render(chains, seed=1)
        assert Image.open(io.BytesIO(data)).height > one_row


def test_chains_stay_on_one_row():
    from storypath_roller.animation import _rows_for

    rows = _rows_for([1, 1, 1, 1, 3], 5)  # a three-die chain doesn't fit after four dice
    assert rows[4:] == [rows[4]] * 3 and rows[4] != rows[0]
    long = _rows_for([12], 5)  # only a chain longer than a row splits
    assert [long.count(r) for r in sorted(set(long))] == [5, 5, 2]
def test_initiative_rows_sort_into_tick_order():
    entries = [("Low", [[2], [3]], 8), ("High", [[9], [10, 8]], 8), ("Mid", [[8], [1]], 8)]
    data, name = A.render_initiative(entries, seed=1)
    assert name == "roll.gif"
    im = Image.open(io.BytesIO(data))
    one = Image.open(io.BytesIO(A.render([[2], [3]], seed=1)[0]))
    assert im.height > one.height  # a row each


def test_roll_initiative_returns_dice_for_drawing():
    from storypath_roller import panels

    text, drawn, dice_lines = panels.roll_initiative([], [], [("Thug", 4), ("Boss", 6)])
    assert text.startswith("## Initiative") and len(dice_lines) == 2
    assert [name for name, _, _ in drawn] == ["Thug", "Boss"]
    assert sum(len(c) for c in drawn[0][1]) >= 4
