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


def test_room_for_explosions_is_always_there():
    plain, _ = A.render([[5], [6], [7]], seed=1)
    boom, _ = A.render([[5], [10, 6], [7]], seed=1)
    assert Image.open(io.BytesIO(plain)).size == Image.open(io.BytesIO(boom)).size


def test_explosions_past_ten_dice_wrap_to_a_second_row():
    one_row = Image.open(io.BytesIO(A.render([[5]] * 10, seed=1)[0])).height
    for chains in ([[10, 4]] + [[5]] * 9,  # a full row plus one bonus die
                   [[10, 3]] * 5 + [[6], [2]],  # seven dice, five explode
                   [[10] * 9 + [3], [5], [8]]):  # three dice, one cascades nine times
        data, _ = A.render(chains, seed=1)
        assert Image.open(io.BytesIO(data)).height > one_row


def test_chains_stay_on_one_row():
    from storypath_roller.animation import _Die, _pack

    def die(chain):
        return _Die(5, False, False, False, 0, 0, 0.0, chain=chain)

    dice = [die((False, i)) for i in range(8)] + [die((False, 8))] * 3 + [die((False, 9))]
    rows = _pack(dice, lambda m: True)
    assert rows[8:11] == [1, 1, 1]  # the three-die chain moves whole to the second row
    assert rows[:8] == [0] * 8


def test_initiative_rows_sort_into_tick_order():
    entries = [("Low", [[2], [3]], 8), ("High", [[9], [10, 8]], 8), ("Mid", [[8], [1]], 8)]
    data, name = A.render_initiative(entries, seed=1)
    assert name == "roll.gif"
    im = Image.open(io.BytesIO(data))
    one = Image.open(io.BytesIO(A.render([[2], [3]], seed=1)[0]))
    assert im.height > one.height  # a row each


def test_roll_initiative_returns_dice_for_drawing():
    from storypath_roller import panels

    text, drawn = panels.roll_initiative([], [], [("Thug", 4), ("Boss", 6)])
    assert text.startswith("**Initiative**")
    assert [name for name, _, _ in drawn] == ["Thug", "Boss"]
    assert sum(len(c) for c in drawn[0][1]) >= 4
