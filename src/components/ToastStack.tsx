export interface ToastItem {
  id: number;
  message: string;
}

interface ToastStackProps {
  toasts: ToastItem[];
}

export function ToastStack({ toasts }: ToastStackProps) {
  if (toasts.length === 0) return null;

  return (
    <div className="fixed bottom-20 left-1/2 -translate-x-1/2 z-50 flex flex-col items-center gap-1.5 pointer-events-none">
      {toasts.map((toast) => (
        <div
          key={toast.id}
          className="px-3 py-1.5 rounded border border-border-active bg-elevated text-xs text-text-primary"
        >
          {toast.message}
        </div>
      ))}
    </div>
  );
}
