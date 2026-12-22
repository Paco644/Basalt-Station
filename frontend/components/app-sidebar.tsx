"use client";

import Image from "next/image";
import { BookOpen, Download, FileCog, Settings, Store, Zap } from "lucide-react";
import type { AppView } from "@/lib/view";
import { cn } from "@/lib/utils";
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
} from "@/components/ui/sidebar";

interface AppSidebarProps {
  view: AppView;
  activeDownloads: number;
  serverRunning: boolean;
  onViewChange: (view: AppView) => void;
}

export default function AppSidebar({
  view,
  activeDownloads,
  serverRunning,
  onViewChange,
}: AppSidebarProps) {
  return (
    <Sidebar collapsible="icon">
      <SidebarHeader className="flex-row items-center gap-2 px-3 py-3">
        <Image
          src="/favicon.ico"
          alt=""
          width={24}
          height={24}
          className="size-6 shrink-0 rounded-sm"
        />
        <span className="truncate text-sm font-semibold group-data-[collapsible=icon]:hidden">
          Basalt Studio
        </span>
      </SidebarHeader>
      <SidebarContent>
        <SidebarGroup>
          <SidebarGroupLabel>Workspace</SidebarGroupLabel>
          <SidebarGroupContent>
            <SidebarMenu className="gap-1">
              <SidebarMenuItem>
                <SidebarMenuButton
                  isActive={view === "serve"}
                  tooltip="Serve"
                  onClick={() => onViewChange("serve")}
                >
                  <Zap className={cn(serverRunning && "fill-primary text-primary")} />
                  <span>Serve</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
              <SidebarMenuItem>
                <SidebarMenuButton
                  isActive={view === "configs" || view === "config-form"}
                  tooltip="Configs"
                  onClick={() => onViewChange("configs")}
                >
                  <FileCog />
                  <span>Configs</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
            </SidebarMenu>
          </SidebarGroupContent>
        </SidebarGroup>
        <SidebarGroup>
          <SidebarGroupLabel>Models</SidebarGroupLabel>
          <SidebarGroupContent>
            <SidebarMenu className="gap-1">
              <SidebarMenuItem>
                <SidebarMenuButton
                  isActive={view === "browser"}
                  tooltip="Model browser"
                  onClick={() => onViewChange("browser")}
                >
                  <Store />
                  <span>Model browser</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
              <SidebarMenuItem>
                <SidebarMenuButton
                  isActive={view === "library"}
                  tooltip="Library"
                  onClick={() => onViewChange("library")}
                >
                  <BookOpen />
                  <span>Library</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
            </SidebarMenu>
          </SidebarGroupContent>
        </SidebarGroup>
      </SidebarContent>
      <SidebarFooter>
        <SidebarMenu className="gap-1">
          <SidebarMenuItem>
            <SidebarMenuButton
              isActive={view === "downloads"}
              tooltip="Downloads"
              onClick={() => onViewChange("downloads")}
            >
              <Download />
              <span>Downloads</span>
            </SidebarMenuButton>
            {activeDownloads > 0 && (
              <SidebarMenuBadge className="bg-primary text-primary-foreground">
                {activeDownloads}
              </SidebarMenuBadge>
            )}
          </SidebarMenuItem>
          <SidebarMenuItem>
            <SidebarMenuButton
              tooltip="Options"
              isActive={view === "options"}
              onClick={() => onViewChange("options")}
            >
              <Settings />
              <span>Options</span>
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarFooter>
    </Sidebar>
  );
}
