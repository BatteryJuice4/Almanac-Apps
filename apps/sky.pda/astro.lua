-- astro.lua: the sun's and the moon's positions and the times they rise and set, from the
-- low-precision formulas of the Astronomical Almanac (sun about 0.01 degree, moon about
-- 0.3 degree: rise and set times within a few minutes). Times are UTC seconds since 1970;
-- angles in degrees; longitude east positive.
local M = {}

local rad, deg = math.pi / 180, 180 / math.pi
local sin, cos, asin, atan = math.sin, math.cos, math.asin, math.atan

local function rev(x) return x - 360 * math.floor(x / 360) end

local function jd(t) return t / 86400 + 2440587.5 end

local function obliquity(n) return 23.439 - 0.0000004 * n end

-- ecliptic longitude of the sun (degrees) at UTC t
function M.sun_longitude(t)
  local n = jd(t) - 2451545.0
  local L = 280.460 + 0.9856474 * n
  local g = (357.528 + 0.9856003 * n) * rad
  return rev(L + 1.915 * sin(g) + 0.020 * sin(2 * g))
end

-- ecliptic longitude, latitude and horizontal parallax of the moon at UTC t
function M.moon_ecliptic(t)
  local T = (jd(t) - 2451545.0) / 36525
  local function s(a, b) return sin((a + b * T) * rad) end
  local function c(a, b) return cos((a + b * T) * rad) end
  local lon = 218.32 + 481267.881 * T + 6.29 * s(134.9, 477198.85) - 1.27 * s(259.2, -413335.38)
              + 0.66 * s(235.7, 890534.23) + 0.21 * s(269.9, 954397.70)
              - 0.19 * s(357.5, 35999.05) - 0.11 * s(186.6, 966404.05)
  local lat = 5.13 * s(93.3, 483202.03) + 0.28 * s(228.2, 960400.87)
              - 0.28 * s(318.3, 6003.18) - 0.17 * s(217.6, -407332.20)
  local par = 0.9508 + 0.0518 * c(134.9, 477198.85) + 0.0095 * c(259.2, -413335.38)
              + 0.0078 * c(235.7, 890534.23) + 0.0028 * c(269.9, 954397.70)
  return rev(lon), lat, par
end

-- altitude above the horizon of a body at ecliptic (lon, lat), seen from (phi, lam) at t
local function altitude(t, lon, lat, phi, lam)
  local n = jd(t) - 2451545.0
  local e = obliquity(n) * rad
  local l, b = lon * rad, lat * rad
  local ra = atan(sin(l) * cos(e) - math.tan(b) * sin(e), cos(l))
  local dec = asin(sin(b) * cos(e) + cos(b) * sin(e) * sin(l))
  local gmst = 280.46061837 + 360.98564736629 * n
  local ha = (gmst + lam) * rad - ra
  return asin(sin(phi * rad) * sin(dec) + cos(phi * rad) * cos(dec) * cos(ha)) * deg
end

function M.sun_altitude(t, phi, lam)
  return altitude(t, M.sun_longitude(t), 0, phi, lam)
end

function M.moon_altitude(t, phi, lam)
  local lon, lat, par = M.moon_ecliptic(t)
  -- seen from the surface, not the centre: the moon sits lower by about its parallax
  return altitude(t, lon, lat, phi, lam) - par * cos(altitude(t, lon, lat, phi, lam) * rad)
end

-- Times between t0 and t1 when f(t) crosses h, found every 10 minutes and refined:
-- {rise = t or nil, set = t or nil, up_all = bool, down_all = bool}
function M.crossings(f, h, t0, t1)
  local out = {}
  local step = 600
  local prev_t, prev = t0, f(t0) - h
  local first = prev
  local any = false
  for t = t0 + step, t1, step do
    local v = f(t) - h
    if (prev < 0) ~= (v < 0) then
      local a, b, fa = prev_t, t, prev
      for _ = 1, 20 do -- to within a second
        local m = (a + b) / 2
        local fm = f(m) - h
        if (fa < 0) == (fm < 0) then a, fa = m, fm else b = m end
      end
      local when = math.floor((a + b) / 2 + 0.5)
      if prev < 0 then out.rise = out.rise or when else out.set = out.set or when end
      any = true
    end
    prev_t, prev = t, v
  end
  if not any then
    out.up_all, out.down_all = first >= 0, first < 0
  end
  return out
end

-- The moon's phase at t: elongation from the sun (0 new, 180 full; waxing below 180),
-- the lit fraction and its age in days.
function M.moon_phase(t)
  local lon, lat = M.moon_ecliptic(t)
  local e = rev(lon - M.sun_longitude(t))
  local cosd = cos(lat * rad) * cos(e * rad)
  return e, (1 - cosd) / 2, e / 360 * 29.530589
end

-- The next time after t that the elongation reaches target (0 new, 180 full)
function M.next_phase(t, target)
  local function off(x) return (rev(select(1, M.moon_phase(x)) - target) + 180) % 360 - 180 end
  local step = 6 * 3600
  local a, fa = t, off(t)
  for _ = 1, 4 * 31 do
    local b = a + step
    local fb = off(b)
    if fa < 0 and fb >= 0 then
      for _ = 1, 30 do
        local m = (a + b) / 2
        if off(m) < 0 then a = m else b = m end
      end
      return math.floor(b + 0.5)
    end
    a, fa = b, fb
  end
  return nil
end

return M
