import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { AlertCircle, Check, Info, X } from "lucide-react";

type Tone = "info" | "success" | "error";
type ToastItem = { id: number; message: string; tone: Tone };

type ToastValue = {
  notify: (message: string, tone?: Tone) => void;
};

const ToastContext = createContext<ToastValue | null>(null);

export function ToastProvider({ children }: { children: ReactNode }) {
  const [items, setItems] = useState<ToastItem[]>([]);
  const counter = useRef(0);

  const notify = useCallback((message: string, tone: Tone = "info") => {
    const id = ++counter.current;
    setItems((current) => [...current.slice(-3), { id, message, tone }]);
    window.setTimeout(() => {
      setItems((current) => current.filter((item) => item.id !== id));
    }, 4200);
  }, []);

  const value = useMemo(() => ({ notify }), [notify]);

  return (
    <ToastContext.Provider value={value}>
      {children}
      <div className="toast-stack" aria-live="polite">
        {items.map((item) => (
          <div key={item.id} className={`toast ${item.tone}`}>
            <span className="toast-icon">
              {item.tone === "success" ? (
                <Check size={14} />
              ) : item.tone === "error" ? (
                <AlertCircle size={14} />
              ) : (
                <Info size={14} />
              )}
            </span>
            <span className="toast-body">{item.message}</span>
            <button
              type="button"
              className="mini-icon-btn"
              aria-label="Dismiss"
              onClick={() =>
                setItems((current) => current.filter((entry) => entry.id !== item.id))
              }
            >
              <X size={12} />
            </button>
          </div>
        ))}
      </div>
    </ToastContext.Provider>
  );
}

export function useToast() {
  const context = useContext(ToastContext);
  if (!context) throw new Error("useToast must be used inside ToastProvider");
  return context;
}
