import torch

from manabot.backends.torch.policy import qk_rms_norm


def test_qk_norm_bounds_logits_in_each_head() -> None:
    # Collinear queries and keys reach the bound even when their raw scales differ.
    q = torch.tensor([[[[3.0, 4.0], [0.0, 5.0]]]]) * 100
    k = q * 0.02
    q, k = qk_rms_norm(q, k, 1.3)
    bound = 1.3 * q.shape[-1] ** 0.5
    scores = (q @ k.transpose(-2, -1)) * q.shape[-1] ** -0.5
    assert (scores.abs() <= bound + 1e-6).all()
    torch.testing.assert_close(
        scores.diagonal(dim1=-2, dim2=-1), torch.full((1, 1, 2), bound)
    )
