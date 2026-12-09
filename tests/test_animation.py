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
    im.seek(n - 1)
    assert im.info["duration"] >= 60_000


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
