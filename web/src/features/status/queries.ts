import { useQuery } from "@tanstack/react-query";
import { api } from "@/api/client";
import { queryKeys } from "@/features/auth/queries";

export function useStatus() {
  return useQuery({
    queryKey: queryKeys.status,
    queryFn: ({ signal }) => api.status(signal),
    refetchInterval: 30_000,
    // Tab ẩn lâu (làm việc ở Zed/PWA): interval bỏ qua fetch khi ẩn và global
    // tắt `refetchOnWindowFocus` — quay lại tab sẽ thấy dữ liệu cũ (ngân sách
    // token, model, banner restart) thêm đến 30s. Status là chỉ đọc nên refetch
    // ngay khi focus trở lại là an toàn và tự nhiên hơn.
    refetchOnWindowFocus: true,
  });
}
