"""Operational and economic assumptions for ND3 cutting time & cost estimation.

NOTE: All numeric rates below are **assumed (mock) factory parameters** for the
proposal because real workshop telemetry / cost sheets are not yet available.
Update these constants (or override via CLI / dict) once real factory data is collected.
"""

from __future__ import annotations

from dataclasses import asdict, dataclass


@dataclass(frozen=True)
class CostAssumptions:
    """Configurable cutting and cost parameters (all marked as assumed values)."""

    # Tốc độ cắt dao tự động (mm/s) — giả định khớp với examples/prediction.json
    cut_speed_mm_s: float = 120.0
    # Tốc độ chạy không tải giữa các mảnh (mm/s) — giả định cho máy cắt CNC vải
    rapid_speed_mm_s: float = 400.0
    # Thời gian hạ/nhấc dao (pierce/lift) cho mỗi mảnh cắt (giây) — giả định
    pierce_time_s: float = 0.25
    # Đơn giá vải nguyên liệu (VND / m²) — giả định khớp với examples/prediction.json
    material_vnd_per_m2: float = 420_000.0
    # Chi phí vận hành máy cắt (VND / phút) — giả định khớp với examples/prediction.json
    machine_vnd_per_min: float = 15_000.0
    # Chi phí nhân công đứng máy (VND / phút) — giả định
    labor_vnd_per_min: float = 5_000.0
    # Ghi chú nguồn tham số (ghi rõ giả định theo quy tắc proposal)
    assumptions_note: str = (
        "Gia dinh (mock) cho proposal, chua co so lieu thuc do tu xuong cat."
    )

    def to_dict(self) -> dict:
        return asdict(self)


# Hệ số hiệu suất baseline theo đề bài: sets_hat = floor(0.84 * n_max)
BASELINE_EFFICIENCY: float = 0.84

DEFAULT_ASSUMPTIONS = CostAssumptions()
