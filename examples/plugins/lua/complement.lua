-- Replaces the secondary color with the complement of the primary color.

local function complement(hex)
  local r = tonumber(hex:sub(2, 3), 16)
  local g = tonumber(hex:sub(4, 5), 16)
  local b = tonumber(hex:sub(6, 7), 16)
  return string.format("#%02x%02x%02x", 255 - r, 255 - g, 255 - b)
end

return {
  on_palette = function(palette)
    return { primary = palette.primary, secondary = complement(palette.primary) }
  end,
}
