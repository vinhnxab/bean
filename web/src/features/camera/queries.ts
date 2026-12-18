import { useQuery } from "@tanstack/react-query";
import { api } from "@/api/client";
import { queryKeys } from "@/features/auth/queries";

/**
 * Danh sách camera của bean-streamer (D33.10) — proxy qua Bean, nguồn chân lý là
 * `cameras.toml` phía relay. Refetch ngắn: cờ `active` (camera nào đang có người
 * xem) đổi bất kỳ lúc nào có người vào/ra, không có sự kiện push riêng.
 */
export function useStreamerCameras() {
  return useQuery({
    queryKey: queryKeys.streamerCameras,
    queryFn: ({ signal }) => api.streamerCameras(signal),
    refetchInterval: 10_000,
    staleTime: 5_000,
  });
}
