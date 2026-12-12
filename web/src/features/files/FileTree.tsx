import { ChevronDownIcon, ChevronRightIcon, FileIcon, FolderIcon } from "lucide-react";
import { useMemo, useState } from "react";

/** Một nút của cây: thư mục có `children`, file thì rỗng. */
type FileNode = {
  name: string;
  /** Đường dẫn tương đối từ gốc workspace — dùng làm key và query đọc file. */
  path: string;
  children: FileNode[];
};

/** Dựng cây từ danh sách đường dẫn phẳng (đã sort ở server). */
function buildTree(paths: string[]): FileNode[] {
  const root: FileNode = { name: "", path: "", children: [] };
  for (const path of paths) {
    let current = root;
    const segments = path.split("/");
    segments.forEach((segment, index) => {
      const nodePath = segments.slice(0, index + 1).join("/");
      let next = current.children.find((child) => child.name === segment);
      if (!next) {
        next = { name: segment, path: nodePath, children: [] };
        current.children.push(next);
      }
      current = next;
    });
  }
  // Thư mục đứng trước file, cùng loại thì theo alphabet — cây dễ quét mắt.
  const sort = (nodes: FileNode[]): FileNode[] =>
    nodes
      .map((node) => ({ ...node, children: sort(node.children) }))
      .sort((a, b) => {
        const dirA = a.children.length > 0 ? 0 : 1;
        const dirB = b.children.length > 0 ? 0 : 1;
        return dirA - dirB || a.name.localeCompare(b.name);
      });
  return sort(root.children);
}

type RowProps = {
  node: FileNode;
  depth: number;
  selectedPath: string | null;
  collapsed: Set<string>;
  onToggle: (path: string) => void;
  onSelect: (path: string) => void;
};

function TreeRow({ node, depth, selectedPath, collapsed, onToggle, onSelect }: RowProps) {
  const isDirectory = node.children.length > 0;
  const isCollapsed = collapsed.has(node.path);
  const selected = selectedPath === node.path;

  if (isDirectory) {
    const Chevron = isCollapsed ? ChevronRightIcon : ChevronDownIcon;
    return (
      <li>
        <button
          type="button"
          onClick={() => onToggle(node.path)}
          aria-expanded={!isCollapsed}
          className="flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-left text-sm hover:bg-accent"
          style={{ paddingLeft: `${depth * 0.875}rem` }}
        >
          <Chevron aria-hidden="true" className="h-3.5 w-3.5 shrink-0 text-muted-foreground" />
          <FolderIcon aria-hidden="true" className="h-4 w-4 shrink-0 text-need" />
          <span className="truncate font-medium">{node.name}</span>
        </button>
        {!isCollapsed ? (
          <ul>
            {node.children.map((child) => (
              <TreeRow
                key={child.path}
                node={child}
                depth={depth + 1}
                selectedPath={selectedPath}
                collapsed={collapsed}
                onToggle={onToggle}
                onSelect={onSelect}
              />
            ))}
          </ul>
        ) : null}
      </li>
    );
  }

  return (
    <li>
      <button
        type="button"
        onClick={() => onSelect(node.path)}
        aria-current={selected ? "true" : undefined}
        className={`flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-left text-sm hover:bg-accent ${
          selected ? "bg-accent font-semibold text-brand" : ""
        }`}
        style={{ paddingLeft: `${depth * 0.875}rem` }}
      >
        <FileIcon aria-hidden="true" className="h-4 w-4 shrink-0 text-muted-foreground" />
        <span className="truncate">{node.name}</span>
      </button>
    </li>
  );
}

type FileTreeProps = {
  /** Danh sách đường dẫn phẳng từ `GET /api/workspace/files`. */
  paths: string[];
  selectedPath: string | null;
  onSelect: (path: string) => void;
};

/**
 * Cây thư mục từ danh sách phẳng. Mặc định mở hết (workspace cá nhân thường
 * nhỏ); thu gọn từng thư mục bằng click — state chỉ nằm trong component này.
 */
export function FileTree({ paths, selectedPath, onSelect }: FileTreeProps) {
  const tree = useMemo(() => buildTree(paths), [paths]);
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());

  function toggle(path: string) {
    setCollapsed((previous) => {
      const next = new Set(previous);
      if (next.has(path)) {
        next.delete(path);
      } else {
        next.add(path);
      }
      return next;
    });
  }

  return (
    // Không dùng role="tree": biome chặn role tương tác trên `ul` (phần tử
    // không tương tác); các nút mở/thư mục/file đã đủ ngữ nghĩa a11y cần thiết.
    <ul className="space-y-0.5">
      {tree.map((node) => (
        <TreeRow
          key={node.path}
          node={node}
          depth={0}
          selectedPath={selectedPath}
          collapsed={collapsed}
          onToggle={toggle}
          onSelect={onSelect}
        />
      ))}
    </ul>
  );
}
