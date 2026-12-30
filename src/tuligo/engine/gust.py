"""A moving gust shared by shallow water and nearby flexible props (SI units)."""
from dataclasses import dataclass
import numpy as np


@dataclass(frozen=True)
class Gust:
    source: tuple[float, float]
    heading: float  # radians from the positive X axis
    speed: float
    width: float  # seconds from arrival to peak

    def __post_init__(self):
        values = (*self.source, self.heading, self.speed, self.width)
        if len(values) != 5 or not np.isfinite(values).all() or min(self.speed, self.width) <= 0:
            raise ValueError("Expected a finite 2D source and positive speed and width")

    def phase(self, x, y, time):
        dx, dy = np.subtract(x, self.source[0]), np.subtract(y, self.source[1])
        return time - (dx*np.cos(self.heading) + dy*np.sin(self.heading))/self.speed

    def pressure(self, x, y, time):
        age = np.maximum(0., self.phase(x, y, time))/self.width
        return age**2 * np.exp(2 - 2*age)

    def ripples(self, x, y, time, amplitude):
        """Wind wrinkles lag the advancing pressure front and propagate more slowly."""
        age = self.phase(x, y, time)
        power = self.pressure(x, y, time)
        z = 0.
        for angle, wavelength, gain in ((0., .107, .54), (.19, .068, .31), (-.31, .049, .15)):
            k = 2*np.pi/wavelength
            omega = np.sqrt((9.81*k + .000073*k**3)*np.tanh(.005*k))
            d = x*np.cos(self.heading + angle) + y*np.sin(self.heading + angle)
            z += gain*np.sin(k*d - omega*time + .47*np.sin(12*y + 8*x))
        return amplitude*power*z*np.clip(age*34., 0., 1.)
