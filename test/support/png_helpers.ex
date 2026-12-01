defmodule SnappyImageDiff.PngHelpers do
  @moduledoc false

  def dimensions(
        <<137, 80, 78, 71, 13, 10, 26, 10, _::32, "IHDR", width::32, height::32, _::binary>>
      ),
      do: {width, height}

  @doc "A PNG header claiming the given dimensions, with no pixel data."
  def header_only(width, height) do
    ihdr = <<width::32, height::32, 8, 6, 0, 0, 0>>

    <<137, 80, 78, 71, 13, 10, 26, 10>> <>
      chunk("IHDR", ihdr) <> chunk("IEND", <<>>)
  end

  defp chunk(type, data) do
    <<byte_size(data)::32, type::binary, data::binary, :erlang.crc32(type <> data)::32>>
  end
end
