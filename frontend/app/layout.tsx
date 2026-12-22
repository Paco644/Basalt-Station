import type { Metadata } from "next";
import type { ReactNode } from "react";
import { ThemeProvider } from "@/components/theme-provider";
import { Toaster } from "@/components/ui/toast";
import { TooltipProvider } from "@/components/ui/tooltip";
import "./globals.css";

export const metadata: Metadata = {
  title: "Basalt Studio",
  description: "Launches the Basalt local inference server on Windows.",
};

export default function RootLayout({ children }: { children: ReactNode }) {
  // next-themes applies the saved/default theme before paint; suppress the
  // expected server/client class difference during hydration.
  return (
    <html lang="en" suppressHydrationWarning>
      <body className="flex min-h-full flex-col bg-background font-sans text-foreground antialiased">
        <ThemeProvider>
          <TooltipProvider>
            <Toaster>{children}</Toaster>
          </TooltipProvider>
        </ThemeProvider>
      </body>
    </html>
  );
}
